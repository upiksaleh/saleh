use std::time::Duration;

use ratatui::layout::Rect;

use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::commands::{CommandId, TrackMoves};
use super::queue::Repeat;
use super::theme::BOLD;
use super::ui::{
    Button, Ui, button_columns, button_rows,
    dialog::content_width,
    layout::{above, below, bottom, top},
    seek::ruler_width,
    text_view::{widest_line, width},
};

pub(super) struct PlayerView {
    pub session: u64,
    pub position: Duration,
    pub preview: Option<Duration>,
    pub info: SeekInfo,
    pub paused: bool,
    pub streaming: bool,
    pub title: String,
    pub surah: String,
    pub ayah: Option<u16>,
    /// How many tracks the queue holds.
    pub queue: usize,
    pub tracks: TrackMoves,
    pub repeat: Repeat,
    pub speed: f64,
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

pub(super) fn controls(ui: &mut Ui<'_, '_, '_>, shell: Rect, player: &PlayerView) {
    let m = ui.messages;
    let title = m.text("player");
    let status = format!("{} · {}", m.text(state(player)), m.text(source(player)));
    let seekable = player.info.seekable && player.info.duration.is_some();
    let notice = (!seekable).then(|| {
        let label = if player.info.duration.is_none() {
            "duration-unknown"
        } else {
            "seek-unavailable"
        };
        m.text(label)
    });
    let mut buttons = vec![Button::new(CommandId::Toggle, m.text(toggle(player))).primary()];
    if seekable {
        buttons.push(Button::with_title(CommandId::Time, m));
    }
    buttons.extend([
        Button::new(CommandId::Credit, m.text("credit")),
        Button::new(CommandId::Back, m.text("action-close")),
    ]);
    let cols = content_width(
        shell,
        &title,
        button_columns(&buttons)
            .max(width(&player.title))
            .max(width(&status))
            .max(ruler_width(player))
            .max(notice.as_deref().map_or(0, widest_line)),
    );
    let height = button_rows(cols, &buttons);
    let notice_rows = notice
        .as_ref()
        .map_or(0, |text| ui.layout.lines(text, cols, false).len() as u16);
    let area = ui.modal(shell, &title, cols, 3 + height + notice_rows, false);
    ui.label(area, &player.title, BOLD);
    ui.label(below(area, 1), &status, ui.styles.muted);
    ui.ruler(top(below(area, 2), 1), player);
    if let Some(notice) = notice {
        ui.paragraph(above(below(area, 3), height), &notice, ui.styles.muted);
    }
    ui.buttons(bottom(area, height), &buttons);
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
