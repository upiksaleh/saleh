use crossterm::event::KeyCode;
use ratatui::{
    layout::Rect,
    text::Line,
    widgets::{Block, Borders, Clear},
};

use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, FrameMap, RowId};
use crate::tui::player::{self, PlayerView, time_label};
use crate::tui::sections::settings::Editions;
use crate::tui::theme::BOLD;

use super::{
    Button, Ui, button_rows,
    layout::{above, after, below, bottom, centered, inset_x, top},
    list::{ListCursor, ListRow},
    menu,
    text_view::{Scroll, shorten},
};

pub(in crate::tui) enum Dialog {
    Menu,
    ReaderActions,
    Editions(Editions),
    Ayahs { cursor: ListCursor, total: u16 },
    Text(TextDialog),
    Input(InputDialog),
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
    Ayah,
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
            Self::Input(_) => Some(Focus::Input),
            Self::Player => Some(Focus::Button(CommandId::Toggle)),
            _ => None,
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
            _ => (),
        }
    }
}

impl Ui<'_, '_, '_> {
    fn modal(&mut self, area: Rect, title: &str, error: bool) -> Rect {
        self.map = FrameMap::default();
        self.map.area = self.frame.area();
        self.marks.clear();
        self.frame.render_widget(Clear, area);
        let title_budget = area.width.saturating_sub(4);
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
        inner
    }
}

pub(in crate::tui) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    shell: Rect,
    dialog: &mut Dialog,
    player: Option<&PlayerView>,
    free_reading: bool,
) {
    let m = ui.messages;
    let (title, height, width) = match dialog {
        Dialog::Menu => ("menu", 7, 30),
        Dialog::ReaderActions => ("actions", 9, 42),
        Dialog::Editions(editions) => {
            let title = if editions.translations_only {
                "translations"
            } else {
                "editions"
            };
            (title, 16, 70)
        }
        Dialog::Ayahs { .. } => ("ayahs", 16, 44),
        Dialog::Text(text) => (text.title, 20, 80),
        Dialog::Input(input) => {
            let title = match input.kind {
                InputKind::Bookmark => "bookmark-name",
                InputKind::Ayah => "jump-ayah",
                InputKind::Time(_) => "time",
            };
            (title, 8, 64)
        }
        Dialog::Player => ("player", 9, 76),
    };
    let height = height.min(shell.height - 2);
    let area = centered(
        top(below(shell, (shell.height - height) / 2), height),
        width,
    );
    let area = inset_x(ui.modal(area, &m.text(title), title == "error"), 1);

    match dialog {
        Dialog::Menu => menu::draw(
            ui,
            area,
            &[
                Button::with_title(CommandId::Library, m),
                Button::with_title(CommandId::Listen, m),
                Button::with_title(CommandId::Bookmarks, m),
                Button::with_title(CommandId::Quit, m),
                Button::new(CommandId::Back, m.text("action-close")),
            ],
        ),
        Dialog::ReaderActions => {
            let mut items = vec![
                Button::new(CommandId::Translations, m.text("translation")),
                Button::new(CommandId::Bookmark, m.text("action-bookmark")),
                Button::with_title(CommandId::Sources, m),
                Button::with_title(CommandId::Copy, m),
                Button::with_title(CommandId::Listen, m),
                Button::new(CommandId::Back, m.text("action-close")),
            ];
            if !free_reading {
                items.remove(0);
            }
            menu::draw(ui, area, &items);
        }
        Dialog::Editions(editions) => editions.render(ui, area),
        Dialog::Ayahs { cursor, total } => {
            let buttons = [
                Button::new(CommandId::OpenSelection, m.text("action-select")).primary(),
                Button::new(CommandId::Jump, m.text("number")),
                Button::new(CommandId::Back, m.text("action-cancel")),
            ];
            let height = button_rows(area.width, &buttons);
            let position = m.format(
                "ayah-position",
                &[
                    ("ayah", &(cursor.selected().unwrap_or(0) + 1).to_string()),
                    ("total", &total.to_string()),
                ],
            );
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
            let mut buttons = vec![];
            if let Some(action) = text.recovery {
                let recovery = if action == CommandId::Restart {
                    Button::with_title(action, m)
                } else {
                    Button::new(action, m.text("action-retry"))
                };
                buttons.push(recovery.primary());
            }
            buttons.push(Button::new(CommandId::Back, m.text("action-close")));
            if text.title == "help" {
                buttons.push(Button::with_title(CommandId::Quit, m));
            }
            let height = button_rows(area.width, &buttons);
            let content = above(area, height + 1);
            let lines = ui
                .layout
                .anchored_lines(&text.body, content.width.saturating_sub(2), false)
                .into_iter()
                .map(|(offset, line)| ((0, offset), line))
                .collect();
            ui.panel_title(content, "", Focus::Text, true);
            ui.scrolled(after(content, 1), lines, &mut text.scroll);
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Input(input) => {
            let label = if matches!(input.kind, InputKind::Bookmark) {
                "action-save"
            } else {
                "action-select"
            };
            let buttons = [
                Button::new(CommandId::OpenSelection, m.text(label)).primary(),
                Button::new(CommandId::Back, m.text("action-cancel")),
            ];
            let placeholder = match input.kind {
                InputKind::Bookmark => m.text("bookmark-name").into_owned(),
                InputKind::Ayah => m.text("number").into_owned(),
                InputKind::Time(_) => player.and_then(|p| p.info.duration).map_or_else(
                    || m.text("time-format").into_owned(),
                    |d| format!("0:00–{}", time_label(d)),
                ),
            };
            ui.input(top(below(area, 1), 1), &input.value, &placeholder);
            let height = button_rows(area.width, &buttons);
            if let Some(error) = &input.error {
                ui.paragraph(above(below(area, 2), height), error, ui.styles.error);
            }
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Player => {
            if let Some(player) = player {
                player::controls(ui, area, player);
            }
        }
    }
}
