use ratatui::layout::Rect;

use crate::tui::commands::CommandId;
use crate::tui::player::{PlayerView, ruler, source, state, time_label, toggle};
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui,
    layout::{after, below, left_of, right_of, top},
};

pub(super) fn height(area: Rect) -> u16 {
    match (area.width, area.height) {
        (0..=35, _) | (_, 0..=15) => 1,
        (_, 16..=23) => 2,
        _ => 3,
    }
}

pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let m = ui.messages;
    ui.background(area, ui.styles.raised);
    let area = if area.height == 3 {
        ui.rule(top(area, 1));
        below(area, 1)
    } else {
        if ui.styles.flat && area.x > 0 {
            ui.divider(Rect::new(area.x - 1, area.y, 1, area.height));
        }
        area
    };
    let status = top(area, 1);
    let button = Button::new(CommandId::Player, m.text(state(player)));
    let cols = ui.button(status, &button);
    let origin = m.text(source(player));
    let row = after(status, cols + 1);
    if area.height == 1 {
        ui.label(
            row,
            &format!("{} · {origin}", time_label(player.position)),
            ui.styles.accent,
        );
    } else {
        let origin_style = if player.streaming {
            ui.styles.muted
        } else {
            ui.styles.ok
        };
        ui.paired(row, &player.title, &origin, BOLD, origin_style);
        let row = below(area, 1);
        let cols = ui.button(row, &Button::new(CommandId::Toggle, m.text(toggle(player))));
        let row = after(row, cols + 1);
        let row = if player.info.seekable && player.info.duration.is_some() {
            let time = Button::with_title(CommandId::Time, m);
            ui.button(right_of(row, time.width()), &time);
            left_of(row, row.width.saturating_sub(time.width() + 1))
        } else {
            row
        };
        ruler(ui, row, player);
    }
}
