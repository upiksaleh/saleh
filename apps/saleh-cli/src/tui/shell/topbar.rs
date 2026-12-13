use ratatui::{layout::Rect, style::Style};

use crate::tui::commands::{CommandContext, CommandId, Keymap};
use crate::tui::sections::Page;
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Ui,
    layout::{after, below, left_of, right_of, top},
    text_view::width,
};

use super::hints;

pub(super) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    chrome: Rect,
    terminal_width: u16,
    page: &Page,
    context: &CommandContext,
    keymap: &Keymap,
    offline: bool,
) {
    let m = ui.messages;
    let selected = match page {
        Page::Listen(_) => CommandId::Listen,
        Page::Bookmarks(_) => CommandId::Bookmarks,
        Page::Reading(reading) if reading.bookmark.is_some() => CommandId::Bookmarks,
        _ => CommandId::Library,
    };
    let sections = [
        (CommandId::Library, m.text("section-quran")),
        (CommandId::Listen, m.text("listen")),
        (CommandId::Bookmarks, m.text("section-saved")),
    ];

    let mut row = top(chrome, 1);
    ui.background(row, ui.styles.surface);
    draw_command(
        ui,
        right_of(row, 1),
        CommandId::Help,
        "?",
        context,
        ui.styles.raised.patch(BOLD),
    );
    row = left_of(
        row,
        row.width
            .saturating_sub(1 + u16::from(terminal_width >= 36)),
    );
    let search = CommandId::QuickOpen;
    let find = if terminal_width >= 80 {
        let label = m.text("action-find");
        hints::shortcut(search, context, keymap)
            .map_or_else(|| label.to_string(), |key| format!("{key} {label}"))
    } else {
        ui.styles.icons.search.into()
    };
    draw_command(
        ui,
        right_of(row, width(&find)),
        search,
        &find,
        context,
        ui.styles.raised.patch(ui.styles.accent),
    );
    row = left_of(row, row.width.saturating_sub(width(&find) + 1));
    if offline {
        let offline = m.text("offline");
        ui.label(right_of(row, width(&offline)), &offline, ui.styles.warn);
        row = left_of(row, row.width.saturating_sub(width(&offline) + 1));
    }

    let compact_section = (terminal_width < 60).then(|| {
        let (_, title) = sections.iter().find(|(id, _)| *id == selected).unwrap();
        // The trigram acquired a second cell in Unicode 16, newer than the renderer's tables.
        format!("{} {title}", ui.styles.icons.menu)
    });
    let brand = if compact_section.as_ref().is_some_and(|label| {
        width(label) + width(&format!("{} Saleh ", ui.styles.icons.brand)) > row.width
    }) {
        ui.styles.icons.brand.to_owned()
    } else {
        format!("{} Saleh", ui.styles.icons.brand)
    };
    draw_command(
        ui,
        row,
        CommandId::Menu,
        &brand,
        context,
        ui.styles.raised.patch(ui.styles.accent).patch(BOLD),
    );
    row = after(row, width(&brand) + 1);
    if let Some(label) = compact_section {
        draw_command(
            ui,
            row,
            CommandId::Menu,
            &label,
            context,
            ui.styles.selected.patch(BOLD),
        );
        row = after(row, width(&label));
    } else {
        for (index, (id, title)) in sections.into_iter().enumerate() {
            if index > 0 {
                ui.label(after(row, 1), "·", ui.styles.faint);
                row = after(row, 3);
            }
            let style = if id == selected {
                ui.styles.selected.patch(BOLD)
            } else {
                ui.styles.raised
            };
            draw_command(ui, row, id, &title, context, style);
            row = after(row, width(&title));
        }
    }

    if row.width >= 8 {
        let location = match page {
            Page::Reading(reading) => format!(
                "{} {}:{}",
                surahs::name(reading.surah),
                reading.surah.number(),
                reading.ayah,
            ),
            _ => m.text(page.section().title()).into_owned(),
        };
        ui.label(
            after(row, 2),
            &format!("{} {location}", ui.styles.icons.path),
            ui.styles.muted,
        );
    }
    ui.rule(below(chrome, 1));
}

fn draw_command(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    id: CommandId,
    label: &str,
    context: &CommandContext,
    style: Style,
) {
    if id.definition().is_active(context) {
        ui.chip(area, id, label, style);
    } else {
        ui.label(area, label, ui.styles.muted);
    }
}
