use ratatui::layout::Rect;

use crate::tui::commands::CommandId;
use crate::tui::sections::Page;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui,
    layout::{after, below, left_of, right_of, top},
    text_view::width,
};

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, page: &Page, offline: bool, full: bool) {
    let m = ui.messages;
    let busy = matches!(page, Page::Listen(b) if b.busy());
    let mut row = top(area, 1);
    if full {
        ui.label(left_of(row, 5), "Saleh", ui.styles.accent.patch(BOLD));
        row = after(row, 7);
        for (action, current) in [
            (CommandId::Library, matches!(page, Page::Home(_))),
            (CommandId::Listen, matches!(page, Page::Listen(_))),
            (CommandId::Bookmarks, matches!(page, Page::Bookmarks(_))),
        ] {
            let button = Button::with_title(action, m);
            let button = if current { button.current() } else { button };
            let cols = if busy {
                ui.label(row, &button.label, ui.styles.muted);
                width(&button.label)
            } else {
                ui.button(row, &button)
            };
            row = after(row, cols + 1);
        }
    } else {
        let button = Button::with_title(CommandId::Menu, m);
        if !busy {
            let cols = ui.button(row, &button);
            row = after(row, cols + 1);
        }
        let label = match page {
            Page::Home(_) | Page::Bookmarks(_) => m.text(page.section().title()),
            _ => "Saleh".into(),
        };
        let tail = if offline {
            width(&m.text("offline")) + 2
        } else {
            0
        };
        ui.label(
            left_of(row, row.width.saturating_sub(tail + 4)),
            &label,
            ui.styles.accent.patch(BOLD),
        );
    }

    let help = Button::new(CommandId::Help, "?");
    if !busy {
        ui.button(right_of(row, help.width()), &help);
    }
    if offline {
        let row = left_of(row, row.width.saturating_sub(help.width() + 2));
        let label = m.text("offline");
        ui.label(right_of(row, width(&label)), &label, ui.styles.warn);
    }
    ui.rule(below(area, 1));
}
