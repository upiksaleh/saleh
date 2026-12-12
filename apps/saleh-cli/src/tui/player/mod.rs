use std::time::Duration;

use ratatui::layout::Rect;

use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::commands::CommandId;
use super::theme::BOLD;
use super::ui::{
    Button, Ui, button_rows,
    layout::{after, below, bottom, left_of, right_of, top},
    text_view::width,
};

pub(super) struct PlayerView {
    pub session: u64,
    pub position: Duration,
    pub preview: Option<Duration>,
    pub info: SeekInfo,
    pub paused: bool,
    pub streaming: bool,
    pub title: String,
}

pub(super) fn source(player: &PlayerView) -> &'static str {
    if player.streaming {
        "audio-stream"
    } else {
        "audio-local"
    }
}

pub(super) fn state(player: &PlayerView) -> &'static str {
    if player.paused {
        "audio-paused"
    } else {
        "audio-playing"
    }
}

pub(super) fn toggle(player: &PlayerView) -> &'static str {
    if player.paused {
        "audio-resume"
    } else {
        "audio-pause"
    }
}

pub(super) fn controls(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let m = ui.messages;
    ui.label(area, &player.title, BOLD);
    ui.label(
        below(area, 1),
        &format!("{} · {}", m.text(state(player)), m.text(source(player))),
        ui.styles.muted,
    );
    ruler(ui, top(below(area, 2), 1), player);
    let seekable = player.info.seekable && player.info.duration.is_some();
    if !seekable {
        let label = if player.info.duration.is_none() {
            "duration-unknown"
        } else {
            "seek-unavailable"
        };
        ui.paragraph(top(below(area, 3), 2), &m.text(label), ui.styles.muted);
    }
    let mut buttons = vec![Button::new(CommandId::Toggle, m.text(toggle(player))).primary()];
    if seekable {
        buttons.push(Button::with_title(CommandId::Time, m));
    }
    buttons.extend([
        Button::new(CommandId::Credit, m.text("credit")),
        Button::new(CommandId::Back, m.text("action-close")),
    ]);
    ui.buttons(bottom(area, button_rows(area.width, &buttons)), &buttons);
}

pub(super) fn ruler(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let shown = player.preview.unwrap_or(player.position);
    let time = time_label(shown);
    let elapsed = if player.preview.is_some() {
        format!("→ {time}")
    } else {
        time.clone()
    };
    let Some(duration) = player.info.duration else {
        ui.label(area, &elapsed, ui.styles.accent);
        return;
    };
    let total = time_label(duration);
    // Keep the track in the same cells as the number of elapsed digits changes.
    let cols = width(&total).max(width(&time)) + 2;
    if !player.info.seekable {
        ui.label(area, &format!("{elapsed} / {total}"), ui.styles.accent);
        return;
    }

    let total_cols = width(&total);
    if area.width < cols + total_cols + 7 {
        ui.label(area, &format!("{elapsed} / {total}"), ui.styles.accent);
        return;
    }
    ui.label(left_of(area, cols), &elapsed, ui.styles.accent);
    ui.label(right_of(area, total_cols), &total, ui.styles.muted);
    let track = after(left_of(area, area.width - total_cols - 1), cols + 1);
    ui.seek_bar(track, player.session, duration, shown);
}

pub(super) fn stop(playback: &mut Option<Box<Playback>>) -> StoreResult<()> {
    if let Some(player) = playback {
        player.checkpoint()?;
    }
    *playback = None;
    Ok(())
}

pub(super) fn time_label(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub(super) fn parse_time(text: &str) -> Option<Duration> {
    let (minutes, seconds) = text.trim().split_once(':')?;
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok().filter(|s| *s < 60)?;
    Some(Duration::from_secs(
        minutes.checked_mul(60)?.checked_add(seconds)?,
    ))
}
