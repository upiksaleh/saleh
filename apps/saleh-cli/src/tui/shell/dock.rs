use ratatui::layout::Rect;

use crate::audio_library::PlaybackRecord;
use crate::tui::commands::{CommandContext, CommandId, Keymap};
use crate::tui::player::{PlayerView, source, state, time_label};
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Ui,
    layout::{after, below, left_of, right_of, top},
    text_view::width,
};

use super::hints;

pub(super) fn height(area: Rect, playing: bool) -> u16 {
    1 + u16::from(playing && area.height >= 20)
}

pub(super) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    player: Option<&PlayerView>,
    last_playback: Option<&PlaybackRecord>,
    progress: Option<(&str, &str)>,
    context: &CommandContext,
    keymap: &Keymap,
) {
    ui.background(area, ui.styles.raised);
    if let Some(player) = player {
        playing(ui, area, player, context);
    } else if let Some((status, title)) = progress {
        let progress = if title.is_empty() {
            status.to_owned()
        } else {
            format!("{status} · {title}")
        };
        ui.label(area, &progress, ui.styles.accent);
    } else {
        idle(ui, area, last_playback, context, keymap);
    }
}

fn idle(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    last_playback: Option<&PlaybackRecord>,
    context: &CommandContext,
    keymap: &Keymap,
) {
    let m = ui.messages;
    let id = CommandId::Resume;
    let title = id.definition().title(m);
    let action = hints::shortcut(id, context, keymap)
        .map_or_else(|| title.to_string(), |key| format!("{key} {title}"));
    let full = format!("○ {} · ", m.text("audio-idle"));
    let status = if width(&full) + width(&action) <= area.width {
        full
    } else {
        format!("○ {} · ", m.text("audio-idle-short"))
    };
    ui.label(area, &status, ui.styles.muted);
    let row = after(area, width(&status));
    if id.definition().is_active(context) {
        ui.chip(
            row,
            id,
            &action,
            ui.styles.surface.patch(ui.styles.accent).patch(BOLD),
        );
    } else {
        ui.label(row, &action, ui.styles.muted);
    }
    let tail = after(row, width(&action));
    if tail.width >= 8 {
        if let Some(record) = last_playback {
            ui.label(
                tail,
                &format!(" · {} · {}", surahs::name(record.surah), record.reciter),
                ui.styles.muted,
            );
        }
    }
}

fn playing(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView, context: &CommandContext) {
    let m = ui.messages;
    let status = top(area, 1);
    let state = m.text(state(player));
    let origin = m.text(source(player));
    let origin_style = if player.streaming {
        ui.styles.muted
    } else {
        ui.styles.ok
    };
    ui.chip(
        status,
        CommandId::Player,
        &state,
        ui.styles.surface.patch(BOLD),
    );
    let row = after(status, width(&state) + 1);
    if area.height == 1 {
        let summary = format!("{} · {origin}", time_label(player.position));
        ui.label(row, &summary, origin_style);
        let tail = after(row, width(&summary));
        if tail.width >= 8 {
            ui.label(tail, &format!(" · {}", player.title), ui.styles.muted);
        }
    } else {
        ui.paired(row, &player.title, &origin, BOLD, origin_style);
        controls(ui, below(area, 1), player, context);
    }
}

fn controls(ui: &mut Ui<'_, '_, '_>, mut row: Rect, player: &PlayerView, context: &CommandContext) {
    let seekable = player.info.seekable && player.info.duration.is_some();
    if seekable {
        ui.chip(row, CommandId::SeekBackward, "◀◀", ui.styles.surface);
        row = after(row, 3);
    }
    let toggle = if player.paused { "▶" } else { "❚❚" };
    ui.chip(row, CommandId::Toggle, toggle, ui.styles.primary);
    row = after(row, width(toggle) + 1);
    if seekable {
        ui.chip(row, CommandId::SeekForward, "▶▶", ui.styles.surface);
        row = after(row, 3);
    }
    if row.width >= 27 && CommandId::Time.definition().is_active(context) {
        let time = CommandId::Time.definition().title(ui.messages);
        ui.chip(
            right_of(row, width(&time)),
            CommandId::Time,
            &time,
            ui.styles.surface,
        );
        row = left_of(row, row.width.saturating_sub(width(&time) + 1));
    }
    ui.ruler(row, player);
}
