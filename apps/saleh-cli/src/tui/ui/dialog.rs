mod help;

use crossterm::event::KeyCode;
use ratatui::{
    layout::Rect,
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
};

use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, FrameMap, RowId};
use crate::tui::palette::Palette;
use crate::tui::player::{self, PlayerView, time_label};
use crate::tui::sections::settings::Editions;
use crate::tui::theme::BOLD;

use super::{
    Button, Ui, button_columns, button_rows,
    layout::{above, after, below, bottom, centered, inset_x, top},
    list::{ListCursor, ListRow},
    palette,
    text_view::{Scroll, shorten, widest_line, width},
};

pub(in crate::tui) use help::body as help_body;

const FRAME_COLS: u16 = 4;
const TEXT_MAX_COLS: u16 = 76;
const HELP_MAX_COLS: u16 = 60 - FRAME_COLS;

pub(in crate::tui) enum Dialog {
    Editions(Editions),
    Ayahs { cursor: ListCursor, total: u16 },
    Text(TextDialog),
    Input(InputDialog),
    Palette(Box<Palette>),
    Player,
}

pub(in crate::tui) struct TextDialog {
    pub title: &'static str,
    pub body: String,
    pub scroll: Scroll,
    pub recovery: Option<CommandId>,
}

#[derive(Clone, Copy)]
pub(in crate::tui) enum InputKind {
    Bookmark,
    Time(u64),
}

pub(in crate::tui) struct InputDialog {
    pub kind: InputKind,
    pub value: String,
    pub error: Option<String>,
}

impl Dialog {
    pub fn preferred_focus(&self) -> Option<Focus> {
        match self {
            Self::Editions(_) | Self::Ayahs { .. } => Some(Focus::List),
            Self::Text(_) => Some(Focus::Text),
            Self::Input(_) | Self::Palette(_) => Some(Focus::Input),
            Self::Player => Some(Focus::Button(CommandId::Toggle)),
        }
    }

    pub fn select_row(&mut self, row: &RowId) -> bool {
        match (self, row) {
            (Self::Editions(editions), RowId::Edition(id)) => editions
                .choices
                .select(|entry| entry.as_ref().map(|edition| edition.installation_id) == *id),
            (Self::Ayahs { cursor, total }, RowId::Ayah(ayah)) if (1..=*total).contains(ayah) => {
                cursor.select(Some(usize::from(*ayah - 1)));
                true
            }
            (Self::Palette(palette), RowId::Palette(index)) => palette.select(*index),
            _ => false,
        }
    }

    pub fn scroll(&mut self, panel: Focus, delta: isize) {
        match (self, panel) {
            (Self::Editions(editions), Focus::List) => editions.choices.scroll(delta),
            (Self::Ayahs { cursor, total }, Focus::List) => {
                cursor.scroll(usize::from(*total), delta)
            }
            (Self::Text(text), Focus::Text) => text.scroll.scroll(delta),
            (Self::Palette(palette), Focus::List) => palette.rows.scroll(delta),
            _ => (),
        }
    }

    pub fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        match (self, focus) {
            (Self::Editions(editions), Some(Focus::List)) => editions.choices.navigate(key),
            (Self::Ayahs { cursor, total }, Some(Focus::List)) => {
                cursor.navigate(usize::from(*total), key)
            }
            (Self::Text(text), Some(Focus::Text)) => text.scroll.navigate(key, true),
            (Self::Palette(palette), Some(Focus::Input)) => palette.navigate(key),
            _ => (),
        }
    }
}

pub(in crate::tui) fn content_width(shell: Rect, title: &str, cols: u16) -> u16 {
    cols.max(width(title))
        .min(shell.width.saturating_sub(FRAME_COLS))
}

impl Ui<'_, '_, '_> {
    pub fn modal(&mut self, shell: Rect, title: &str, cols: u16, rows: u16, error: bool) -> Rect {
        let height = rows.saturating_add(2).min(shell.height.saturating_sub(2));
        let area = centered(
            top(below(shell, (shell.height - height) / 2), height),
            cols.saturating_add(FRAME_COLS),
        );
        self.map = FrameMap::default();
        self.map.area = self.frame.area();
        self.marks.clear();
        self.frame.render_widget(Clear, area);
        let title_budget = area.width.saturating_sub(FRAME_COLS);
        let title_style = if error {
            self.styles.error
        } else {
            self.styles.accent
        };
        let block = Block::default()
            .title(Line::styled(
                format!(" {} ", shorten(title, title_budget)),
                title_style.patch(BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(self.styles.line)
            .style(self.styles.raised);
        let inner = block.inner(area);
        self.frame.render_widget(block, area);
        self.modal = Some(area);
        inset_x(inner, 1)
    }
}

pub(in crate::tui) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    shell: Rect,
    dialog: &mut Dialog,
    player: Option<&PlayerView>,
) {
    let m = ui.messages;
    match dialog {
        Dialog::Editions(editions) => editions.render(ui, shell),
        Dialog::Ayahs { cursor, total } => {
            let title = m.text("ayahs");
            let buttons = [
                Button::new(CommandId::OpenSelection, m.text("action-select")).primary(),
                Button::new(CommandId::Jump, m.text("number")),
                Button::new(CommandId::Back, m.text("action-cancel")),
            ];
            let position = m.format(
                "ayah-position",
                &[
                    ("ayah", &(cursor.selected().unwrap_or(0) + 1).to_string()),
                    ("total", &total.to_string()),
                ],
            );
            let cols = content_width(
                shell,
                &title,
                button_columns(&buttons).max(width(&position) + 2),
            );
            let height = button_rows(cols, &buttons);
            let area = ui.modal(shell, &title, cols, *total + height + 1, false);
            ui.panel_title(area, &position, Focus::List, true);
            ui.list(
                above(below(area, 1), height),
                cursor,
                usize::from(*total),
                true,
                |index| {
                    let ayah = index as u16 + 1;
                    ListRow::new(RowId::Ayah(ayah), format!("{ayah}"))
                },
            );
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Text(text) => {
            let title = m.text(text.title);
            let is_help = text.title == "help";
            let mut buttons = vec![];
            if let Some(action) = text.recovery {
                let recovery = if action == CommandId::Restart {
                    Button::with_title(action, m)
                } else {
                    Button::new(action, m.text("action-retry"))
                };
                buttons.push(recovery.primary());
            }
            if !is_help {
                buttons.push(Button::new(CommandId::Back, m.text("action-close")));
            }
            let max_cols = if is_help {
                HELP_MAX_COLS
            } else {
                TEXT_MAX_COLS
            };
            let cols = content_width(
                shell,
                &title,
                widest_line(&text.body)
                    .saturating_add(2)
                    .min(max_cols)
                    .max(button_columns(&buttons)),
            );
            let height = button_rows(cols, &buttons);
            // Help rows are a table: cut long titles instead of wrapping them under the keys.
            let body = if is_help {
                let cut = |line| shorten(line, cols.saturating_sub(2));
                text.body.lines().map(cut).collect::<Vec<_>>().join("\n")
            } else {
                text.body.clone()
            };
            let lines: Vec<_> = ui
                .layout
                .anchored_lines(&body, cols.saturating_sub(2), false)
                .into_iter()
                .map(|(offset, line)| ((0, offset), line))
                .collect();
            let footer = if buttons.is_empty() { 0 } else { height + 1 };
            let rows = u16::try_from(lines.len())
                .unwrap_or(u16::MAX)
                .saturating_add(footer);
            let area = ui.modal(shell, &title, cols, rows, text.title == "error");
            let content = above(area, footer);
            ui.panel_title(content, "", Focus::Text, true);
            ui.scrolled(after(content, 1), lines, &mut text.scroll);
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Input(input) => {
            let (title, label) = match input.kind {
                InputKind::Bookmark => ("bookmark-name", "action-save"),
                InputKind::Time(_) => ("time", "action-select"),
            };
            let title = m.text(title);
            let buttons = [
                Button::new(CommandId::OpenSelection, m.text(label)).primary(),
                Button::new(CommandId::Back, m.text("action-cancel")),
            ];
            let placeholder = match input.kind {
                InputKind::Bookmark => m.text("bookmark-name").into_owned(),
                InputKind::Time(_) => player.and_then(|p| p.info.duration).map_or_else(
                    || m.text("time-format").into_owned(),
                    |d| format!("0:00–{}", time_label(d)),
                ),
            };
            let error_cols = input.error.as_deref().map_or(0, widest_line);
            let field_cols = (width(&placeholder) + 2).max(20);
            let cols = content_width(
                shell,
                &title,
                button_columns(&buttons).max(field_cols).max(error_cols),
            );
            let height = button_rows(cols, &buttons);
            let errors = input
                .error
                .as_ref()
                .map_or_else(Vec::new, |message| ui.layout.lines(message, cols, false));
            let rows = u16::try_from(errors.len())
                .unwrap_or(u16::MAX)
                .saturating_add(height + 1);
            let area = ui.modal(shell, &title, cols, rows, false);
            ui.input(top(area, 1), &input.value, &placeholder);
            if !errors.is_empty() {
                ui.frame.render_widget(
                    Paragraph::new(errors).style(ui.styles.error),
                    above(below(area, 1), height),
                );
            }
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Palette(palette) => palette::draw(ui, shell, palette),
        Dialog::Player => {
            if let Some(player) = player {
                player::controls(ui, shell, player);
            }
        }
    }
}
