use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use crate::bookmarks::Bookmark;
use crate::tui::commands::Action;
use crate::tui::hit::{Focus, RowId};
use crate::tui::sections::Section;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_rows,
    layout::{above, below, bottom},
    list::{Choices, ListRow},
};

pub(in crate::tui) type Saved = Choices<(String, Bookmark)>;

impl Section for Saved {
    fn title(&self) -> &'static str {
        "bookmarks"
    }

    fn shortcut(&self, key: KeyCode) -> Option<Action> {
        (key == KeyCode::Char('i')).then_some(Action::Details)
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, wide: bool) {
        let m = ui.messages;
        let mut actions = vec![];
        if self.selected().is_some() {
            actions.push(Button::new(Action::Primary, m.text("action-open")).primary());
            actions.push(Button::new(Action::Details, m.text("action-details")));
        }
        actions.push(Button::new(Action::Back, m.text("action-back")));
        let height = button_rows(area.width, &actions);
        let area = {
            ui.buttons(bottom(area, height), &actions);
            above(area, height)
        };
        let (list, right) = if wide {
            let (list, right) = ui.split(area, area.width - 47);
            (list, Some(right))
        } else {
            (area, None)
        };

        ui.panel_title(list, &m.text("bookmarks"), Focus::List, true);
        let mut list = below(list, 1);
        if let Some((name, bookmark)) = self.selected() {
            if let Some(right) = right {
                ui.label(right, name, BOLD);
                ui.paragraph(below(right, 2), &bookmark.to_string(), ui.styles.muted);
            } else {
                ui.label(
                    list,
                    &format!("{name} · {}", bookmark.address()),
                    ui.styles.muted,
                );
                list = below(list, 1);
            }
        }
        if self.rows.is_empty() {
            ui.paragraph(list, &m.text("no-bookmarks"), ui.styles.muted);
        } else {
            ui.list(list, &mut self.cursor, self.rows.len(), true, |index| {
                let (name, b) = &self.rows[index];
                ListRow::new(RowId::Bookmark(name.clone()), name).hint(b.address())
            });
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Bookmark(name) => self.select(|(stored, _)| stored == name),
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            self.scroll(delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) {
            self.navigate(key);
        }
    }
}
