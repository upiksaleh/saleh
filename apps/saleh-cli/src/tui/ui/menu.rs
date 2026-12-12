use ratatui::layout::Rect;

use super::{
    Button, Ui,
    layout::{below, top},
};

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, items: &[Button<'_>]) {
    for (index, button) in items.iter().enumerate() {
        ui.button(top(below(area, index as u16), 1), button);
    }
}
