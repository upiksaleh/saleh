use ratatui::layout::Rect;

use crate::tui::sections::Page;
use crate::tui::theme::tokens::{ACCENT, MUTED};
use crate::tui::ui::{Ui, layout::after, text_view::width};

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, page: &Page, notice: Option<&str>) {
    if let Some(notice) = notice {
        ui.label(area, notice, ACCENT);
        return;
    }
    let m = ui.messages;
    let choices: &[(&str, &str)] = match page {
        Page::Home(home) if home.query().is_some() => &[
            ("Esc", "action-cancel"),
            ("Enter", "reading"),
            ("↑↓", "action-move"),
        ],
        Page::Home(home) if !home.has_surahs() => &[
            ("Tab", "action-focus"),
            ("r", "action-refresh"),
            ("q", "action-quit"),
        ],
        Page::Home(_) => &[
            ("↑↓", "action-move"),
            ("Enter", "reading"),
            ("/", "action-search"),
            ("Tab", "action-focus"),
            ("q", "action-quit"),
        ],
        Page::Reading(_) => &[
            ("Esc", "action-back"),
            ("↑↓", "action-ayah"),
            ("PgUp/PgDn", "action-scroll"),
            ("Tab", "action-focus"),
            ("l", "listen"),
        ],
        Page::Listen(_) | Page::Bookmarks(_) => &[
            ("Esc", "action-back"),
            ("↑↓", "action-move"),
            ("Tab", "action-focus"),
        ],
    };
    let mut remaining = area;
    for (key, label) in choices {
        let hint = format!("{key} {}", m.text(label));
        let cols = width(&hint);
        if cols <= remaining.width {
            ui.label(remaining, &hint, MUTED);
            remaining = after(remaining, cols + 3);
        }
    }
}
