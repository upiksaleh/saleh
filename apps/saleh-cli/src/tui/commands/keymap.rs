use crossterm::event::KeyCode;

use crate::tui::sections::Page;
use crate::tui::ui::dialog::Dialog;

use super::Action;

pub(in crate::tui) fn shortcut(
    page: &Page,
    dialog: Option<&Dialog>,
    playing: bool,
    key: KeyCode,
) -> Option<Action> {
    if let Some(dialog) = dialog {
        return match (dialog, key) {
            (Dialog::Input(_), _) => None,
            (_, KeyCode::Char('q')) => Some(Action::Quit),
            (Dialog::Editions(_), KeyCode::Char('i')) => Some(Action::Details),
            (Dialog::Ayahs { .. }, KeyCode::Char('g')) => Some(Action::Jump),
            (Dialog::Player, KeyCode::Char(' ')) => Some(Action::Toggle),
            (Dialog::Player, KeyCode::Char('i')) => Some(Action::Credit),
            _ => None,
        };
    }
    match key {
        KeyCode::Char('q') => Some(Action::Quit),
        KeyCode::Char(' ') if playing => Some(Action::Toggle),
        KeyCode::Char('?') => Some(Action::Help),
        KeyCode::Char('p') if playing => Some(Action::Player),
        KeyCode::Char('l') => Some(Action::Listen),
        KeyCode::Char('b') => Some(Action::Bookmarks),
        KeyCode::Char('i') if playing && !matches!(page, Page::Listen(_)) => Some(Action::Credit),
        _ => page.section().shortcut(key),
    }
}
