use ratatui::layout::Rect;

use crate::tui::commands::Action;

use super::{
    Button, Ui,
    layout::{below, top},
};

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, items: &[(Action, &str)]) {
    let m = ui.messages;
    for (index, &(action, name)) in items.iter().enumerate() {
        ui.button(
            top(below(area, index as u16), 1),
            &Button::new(action, m.text(name)),
        );
    }
}
