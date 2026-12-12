use ratatui::layout::Rect;

use super::app::{PlayerView, time_label};
use super::interaction::Action;
use super::widgets::{
    ACCENT, BOLD, Button, MUTED, SURFACE, Ui, after, below, button_rows, left_of, right_of, top,
    width,
};

pub(super) fn height(area: Rect) -> u16 {
    match (area.width, area.height) {
        (0..=35, _) | (_, 0..=15) => 1,
        (_, 16..=23) => 2,
        _ => 3,
    }
}

fn source(player: &PlayerView) -> &'static str {
    if player.streaming {
        "audio-stream"
    } else {
        "audio-local"
    }
}

fn state(player: &PlayerView) -> &'static str {
    if player.paused {
        "audio-paused"
    } else {
        "audio-playing"
    }
}

fn toggle(player: &PlayerView) -> &'static str {
    if player.paused {
        "audio-resume"
    } else {
        "audio-pause"
    }
}

pub(super) fn bar(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let m = ui.messages;
    ui.background(area, SURFACE);
    let area = if area.height == 3 {
        ui.rule(top(area, 1));
        below(area, 1)
    } else {
        area
    };
    let status = top(area, 1);
    let button = Button::new(Action::Player, m.text(state(player)));
    let cols = ui.button(status, &button);
    let origin = m.text(source(player));
    let row = after(status, cols + 1);
    if area.height == 1 {
        ui.label(
            row,
            &format!("{} · {origin}", time_label(player.position)),
            ACCENT,
        );
    } else {
        ui.paired(row, &player.title, &origin, BOLD);
        let row = below(area, 1);
        let cols = ui.button(row, &Button::new(Action::Toggle, m.text(toggle(player))));
        let row = after(row, cols + 1);
        let row = if player.info.seekable && player.info.duration.is_some() {
            let time = Button::new(Action::Time, m.text("time"));
            ui.button(right_of(row, time.width()), &time);
            left_of(row, row.width.saturating_sub(time.width() + 1))
        } else {
            row
        };
        ruler(ui, row, player);
    }
}

pub(super) fn controls(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let m = ui.messages;
    ui.label(area, &player.title, BOLD);
    ui.label(
        below(area, 1),
        &format!("{} · {}", m.text(state(player)), m.text(source(player))),
        MUTED,
    );
    ruler(ui, top(below(area, 2), 1), player);
    let seekable = player.info.seekable && player.info.duration.is_some();
    if !seekable {
        let label = if player.info.duration.is_none() {
            "duration-unknown"
        } else {
            "seek-unavailable"
        };
        ui.paragraph(top(below(area, 3), 2), &m.text(label), MUTED);
    }
    let mut buttons = vec![Button::new(Action::Toggle, m.text(toggle(player))).primary()];
    if seekable {
        buttons.push(Button::new(Action::Time, m.text("time")));
    }
    buttons.extend([
        Button::new(Action::Credit, m.text("credit")),
        Button::new(Action::Back, m.text("action-close")),
    ]);
    ui.buttons(
        super::widgets::bottom(area, button_rows(area.width, &buttons)),
        &buttons,
    );
}

fn ruler(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let shown = player.preview.unwrap_or(player.position);
    let time = time_label(shown);
    let elapsed = if player.preview.is_some() {
        format!("→ {time}")
    } else {
        time.clone()
    };
    let Some(duration) = player.info.duration else {
        ui.label(area, &elapsed, ACCENT);
        return;
    };
    let total = time_label(duration);
    // Keep the track in the same cells as the number of elapsed digits changes.
    let cols = width(&total).max(width(&time)) + 2;
    if !player.info.seekable {
        ui.label(area, &format!("{elapsed} / {total}"), ACCENT);
        return;
    }

    let total_cols = width(&total);
    if area.width < cols + total_cols + 7 {
        ui.label(area, &format!("{elapsed} / {total}"), ACCENT);
        return;
    }
    ui.label(left_of(area, cols), &elapsed, ACCENT);
    ui.label(right_of(area, total_cols), &total, MUTED);
    let track = after(left_of(area, area.width - total_cols - 1), cols + 1);
    ui.seek_bar(track, player.session, duration, shown);
}
