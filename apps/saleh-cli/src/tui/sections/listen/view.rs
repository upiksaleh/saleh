use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use crate::tui::commands::Action;
use crate::tui::hit::{Focus, RowId};
use crate::tui::sections::Section;
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_rows, edit_input,
    layout::{above, below, bottom, top},
    list::{Choices, ListRow},
};

use super::{
    Browser,
    screen::{Screen, details, recording_status},
};

impl Section for Browser {
    fn title(&self) -> &'static str {
        self.screen().title()
    }

    fn preferred_focus(&self) -> Focus {
        if matches!(self.screen(), Screen::Search(_)) {
            Focus::Input
        } else {
            Focus::List
        }
    }

    fn shortcut(&self, key: KeyCode) -> Option<Action> {
        match key {
            KeyCode::Char('/') => Some(Action::Catalog),
            KeyCode::Char('0') => Some(Action::Restart),
            KeyCode::Char('d') => Some(Action::Download),
            KeyCode::Char('i') => Some(Action::Details),
            _ => None,
        }
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, wide: bool) {
        let m = ui.messages;
        let busy = self.busy();
        let screen = self.screen();
        let search = matches!(screen, Screen::Search(_));
        let mut actions = vec![];
        if !busy {
            if screen.has_selection() {
                actions
                    .push(Button::new(Action::Primary, m.text(screen.primary_label())).primary());
                match screen {
                    Screen::Installed(_) => {
                        actions.push(Button::new(Action::Restart, m.text("action-from-start")))
                    }
                    Screen::Surahs { .. } => {
                        actions.push(Button::new(Action::Download, m.text("action-download")))
                    }
                    _ => (),
                }
                if !search {
                    actions.push(Button::new(Action::Details, m.text("action-details")));
                }
            }
            if matches!(screen, Screen::Installed(_)) {
                actions.push(Button::new(Action::Catalog, m.text("catalog-search")));
            }
        }
        if !busy || self.downloading() {
            actions.push(Button::new(Action::Back, m.text("action-back")));
        }

        let status = self.status.as_deref();
        let action_height = button_rows(area.width, &actions);
        let status_height = if status.is_some() && busy {
            2
        } else {
            u16::from(status.is_some())
        };
        if let Some(status) = status {
            ui.paragraph(
                top(bottom(area, status_height + action_height), status_height),
                status,
                ui.styles.accent,
            );
        }
        ui.buttons(bottom(area, action_height), &actions);
        let area = above(area, status_height + action_height);
        let (list, right) = if wide && !search {
            let (list, right) = ui.split(area, area.width - 43);
            (list, Some(right))
        } else {
            (area, None)
        };

        let title = match screen {
            Screen::Surahs { code, .. } => format!("{} · {code}", m.text(screen.title())),
            _ => m.text(screen.title()).into_owned(),
        };
        if search {
            ui.label(list, &title, BOLD);
        } else {
            ui.panel_title(list, &title, Focus::List, !busy);
        }
        let mut list = below(list, 1);
        let selection = self
            .pending_label()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| screen.selection());
        if let Some(right) = right {
            if let Some(details) = details(screen, m) {
                ui.paragraph(below(right, 1), &details, ui.styles.muted);
            }
        } else if let Some(selected) = selection {
            ui.label(list, &selected, ui.styles.muted);
            list = below(list, 1);
        }
        let offline = self.offline;
        match self.screen_mut() {
            Screen::Search(query) => {
                ui.paragraph(top(list, 2), &m.text("audio-search"), ui.styles.muted);
                let field = top(below(list, 2), 1);
                if busy {
                    ui.label(field, query, ui.styles.base);
                } else {
                    ui.input(field, query, &m.text("action-find"));
                }
            }
            Screen::Installed(rows) if rows.rows.is_empty() => {
                let mut label = m.text("audio-empty").into_owned();
                if offline {
                    label.push('\n');
                    label.push_str(&m.text("audio-offline"));
                }
                ui.paragraph(list, &label, ui.styles.muted);
            }
            Screen::Installed(rows) => draw_choices(ui, list, rows, !busy, |r| {
                let installation = r.installation.map_or(String::new(), |id| format!("#{id} "));
                let label = format!(
                    "{installation}{:03}  {} · {}",
                    r.surah.number(),
                    surahs::name(r.surah),
                    r.reciter
                );
                let state = if list.width >= 38 {
                    recording_status(r)
                } else if r.available {
                    "audio-local"
                } else {
                    "missing"
                };
                ListRow::new(
                    RowId::Recording(r.surah, r.installation, r.digest.clone()),
                    label,
                )
                .hint(m.text(state))
            }),
            Screen::Reciters(rows) => draw_choices(ui, list, rows, !busy, |r| {
                ListRow::new(RowId::Reciter(r.code.clone()), &r.name).hint(&r.code)
            }),
            Screen::Sets(rows) => draw_choices(ui, list, rows, !busy, |r| {
                ListRow::new(RowId::Set(r.code.clone()), &r.code).hint(format!(
                    "{} · {}",
                    r.style,
                    r.riwayahs.join(", ")
                ))
            }),
            Screen::Surahs { choices, .. } => draw_choices(ui, list, choices, !busy, |&id| {
                ListRow::new(
                    RowId::Surah(id),
                    format!("{:03}  {}", id.number(), surahs::name(id)),
                )
            }),
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        !self.busy() && self.screen_mut().select(row)
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            self.screen_mut().scroll(delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) && !self.busy() {
            self.screen_mut().navigate(key);
        }
    }

    fn edit_input(&mut self, key: KeyCode) {
        if !self.busy() {
            if let Screen::Search(query) = self.screen_mut() {
                edit_input(query, key);
            }
        }
    }
}

fn draw_choices<T>(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    choices: &mut Choices<T>,
    enabled: bool,
    row: impl Fn(&T) -> ListRow,
) {
    if choices.rows.is_empty() {
        ui.paragraph(area, &ui.messages.text("audio-no-matches"), ui.styles.muted);
    } else {
        ui.list(
            area,
            &mut choices.cursor,
            choices.rows.len(),
            enabled,
            |index| row(&choices.rows[index]),
        );
    }
}
