use ratatui::layout::Rect;

use crate::tui::commands::CommandId;
use crate::tui::hit::RowId;
use crate::tui::palette::{Mode, Palette, Row};

use super::{
    Button, Ui, button_rows,
    dialog::content_width,
    layout::{above, below, bottom, top},
    list::ListRow,
    text_view::width,
};

const MAX_WIDTH: u16 = 74;
const MAX_RESULTS: u16 = 14;

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, shell: Rect, palette: &mut Palette) {
    let frame = ui.frame.area();
    let shell = Rect::new(frame.x, shell.y, frame.width, shell.height);
    let messages = ui.messages;
    let title = messages.text(palette.mode.title());
    let cols = content_width(shell, &title, MAX_WIDTH);
    let placeholder = messages.text(match palette.mode {
        Mode::QuickOpen => "palette-quick-placeholder",
        Mode::Commands => "palette-command-placeholder",
        Mode::Themes => "palette-theme-placeholder",
    });
    let mut buttons = Vec::new();
    if palette.selected().is_some() {
        buttons
            .push(Button::new(CommandId::OpenSelection, messages.text("action-select")).primary());
    }
    buttons.push(Button::new(CommandId::Back, messages.text("action-close")));
    let footer = button_rows(cols, &buttons);
    let height = u16::try_from(palette.rows.rows.len()).unwrap_or(u16::MAX);
    let area = ui.modal(
        shell,
        &title,
        cols,
        height.clamp(1, MAX_RESULTS) + footer + 1,
        false,
    );
    ui.input(top(area, 1), &palette.query, &placeholder);
    let body = above(below(area, 1), footer);
    if palette.rows.rows.is_empty() {
        let empty = messages.text("palette-empty");
        ui.paragraph(
            body,
            palette.empty.as_deref().unwrap_or(&empty),
            ui.styles.muted,
        );
    } else {
        ui.list(
            body,
            &mut palette.rows.cursor,
            palette.rows.rows.len(),
            true,
            |index| match &palette.rows.rows[index] {
                Row::Heading(group) => ListRow::heading(group.title(messages)),
                Row::Item(item) => {
                    let hint = if width(&item.hint) > body.width / 3 {
                        item.hint.split(" · ").next().unwrap_or_default()
                    } else {
                        &item.hint
                    };
                    ListRow::new(RowId::Palette(index), &item.label).hint(hint)
                }
            },
        );
    }
    ui.buttons(bottom(area, footer), &buttons);
}
