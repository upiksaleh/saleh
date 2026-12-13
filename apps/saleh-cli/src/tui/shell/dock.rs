use std::time::Duration;

use ratatui::layout::Rect;

use crate::audio_library::PlaybackRecord;
use crate::tui::commands::{CommandContext, CommandId, Keymap};
use crate::tui::player::{PlayerView, source, time_label};
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Ui,
    layout::{after, below, left_of, right_of, top},
    text_view::{shorten, width},
};

use super::hints;

/// Columns from which the one-row dock has room for a seek bar.
const ONE_ROW_BAR_COLS: u16 = 46;
const GAP: u16 = 3;
const MIN_TITLE_COLS: u16 = 12;

pub(super) fn height(area: Rect, playing: bool) -> u16 {
    1 + u16::from(playing && area.height >= 20)
}

pub(super) struct Idle<'a> {
    pub record: Option<&'a PlaybackRecord>,
    pub position: Option<Duration>,
}

pub(super) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    player: Option<&PlayerView>,
    last: &Idle<'_>,
    progress: Option<(&str, &str)>,
    context: &CommandContext,
    keymap: &Keymap,
) {
    ui.background(area, ui.styles.raised);
    if let Some(player) = player {
        if area.height >= 2 {
            two_rows(ui, area, player);
        } else {
            one_row(ui, area, player);
        }
    } else if let Some((status, title)) = progress {
        let progress = if title.is_empty() {
            status.to_owned()
        } else {
            format!("{status} · {title}")
        };
        ui.label(area, &progress, ui.styles.accent);
    } else {
        idle(ui, area, last, context, keymap);
    }
}

fn idle(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    last: &Idle<'_>,
    context: &CommandContext,
    keymap: &Keymap,
) {
    let m = ui.messages;
    ui.label(area, "○", ui.styles.faint);
    let text = after(area, 2);
    let id = CommandId::Resume;
    let key = hints::shortcut(id, context, keymap).filter(|_| id.definition().is_active(context));
    let title = id.definition().title(m);
    let mut choices = Vec::new();
    if let Some(record) = last.record {
        let reciter = record.reciter.as_str();
        let surah = surahs::name(record.surah);
        if let Some(position) = last.position.filter(|p| !p.is_zero()) {
            let position = time_label(position);
            choices.push(format!("{title} {reciter} · {surah} · {position}"));
        }
        choices.extend([
            format!("{title} {reciter} · {surah}"),
            format!("{title} {surah}"),
        ]);
    }
    choices.push(title.to_string());
    let chips = choices.into_iter().map(|label| {
        key.as_deref()
            .map_or_else(|| label.clone(), |key| format!("{key} {label}"))
    });
    // Drop the details first, then shorten the status, and keep the action
    // while it fits.
    let full = m.text("audio-idle");
    let short = m.text("audio-idle-short");
    let layout = key.as_ref().and_then(|_| {
        let chips = chips.collect::<Vec<_>>();
        [&full, &short].into_iter().find_map(|status| {
            let row = after(text, width(status) + GAP);
            chips
                .iter()
                .find(|chip| width(chip) <= row.width)
                .map(|chip| (status.clone(), row, chip.clone()))
        })
    });
    let Some((status, row, chip)) = layout else {
        ui.label(text, &full, ui.styles.muted);
        return;
    };
    ui.label(text, &status, ui.styles.muted);
    ui.chip(row, id, &chip, ui.styles.raised);
    if let Some(key) = key.as_deref() {
        ui.label(
            row,
            key,
            ui.styles.raised.patch(ui.styles.accent).patch(BOLD),
        );
    }
}

fn state_icon(ui: &Ui<'_, '_, '_>, player: &PlayerView) -> &'static str {
    if player.paused {
        ui.styles.icons.pause
    } else {
        ui.styles.icons.play
    }
}

fn source_label(ui: &Ui<'_, '_, '_>, player: &PlayerView, mark: bool) -> String {
    let text = ui.messages.text(source(player));
    if mark && !player.streaming {
        format!("{text} {}", ui.styles.icons.done)
    } else {
        text.into_owned()
    }
}

fn two_rows(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let row = top(area, 1);
    let icon = state_icon(ui, player);
    let source = source_label(ui, player, true);
    let source_style = if player.streaming {
        ui.styles.warn
    } else {
        ui.styles.muted
    };
    let ayah = player.ayah.map(|ayah| {
        ui.messages
            .format("audio-ayah-estimate", &[("ayah", &ayah.to_string())])
            .into_owned()
    });
    // The title and the source stay when the row is short; the ayah estimate goes first.
    let lead = width(icon) + 1;
    let mut right = vec![(source, source_style)];
    let reserved =
        |items: &[(String, _)]| -> u16 { items.iter().map(|(text, _)| width(text) + GAP).sum() };
    if let Some(ayah) = ayah {
        let mut with_ayah = vec![(ayah, ui.styles.ok)];
        with_ayah.extend(right.iter().cloned());
        if row.width.saturating_sub(lead + reserved(&with_ayah)) >= MIN_TITLE_COLS {
            right = with_ayah;
        }
    }
    let title_cols = row.width.saturating_sub(lead + reserved(&right));
    let title = shorten(&player.title, title_cols).into_owned();
    let heading = format!("{icon} {title}");
    ui.chip(
        row,
        CommandId::Player,
        &heading,
        ui.styles.raised.patch(BOLD),
    );
    ui.label(
        row,
        icon,
        ui.styles.raised.patch(ui.styles.accent).patch(BOLD),
    );
    let mut x = row.x + row.width;
    for (text, style) in right.iter().rev() {
        let cols = width(text);
        if x < row.x + width(&heading) + GAP + cols {
            break;
        }
        x -= cols;
        ui.label(Rect::new(x, row.y, cols, 1), text, *style);
        x = x.saturating_sub(GAP);
    }

    controls(ui, below(area, 1), player);
}

fn controls(ui: &mut Ui<'_, '_, '_>, mut row: Rect, player: &PlayerView) {
    let seekable = player.info.seekable && player.info.duration.is_some();
    let icons = ui.styles.icons;
    let toggle = format!(
        " {} ",
        if player.paused {
            icons.play
        } else {
            icons.pause
        }
    );
    let back = format!(" {} ", icons.back);
    let forward = format!(" {} ", icons.forward);
    let buttons = [
        (CommandId::SeekBackward, back.as_str(), seekable),
        (CommandId::Toggle, toggle.as_str(), true),
        (CommandId::SeekForward, forward.as_str(), seekable),
    ];
    for (id, label, shown) in buttons {
        if !shown {
            continue;
        }
        let style = if id == CommandId::Toggle {
            ui.styles.primary
        } else {
            ui.styles.surface
        };
        ui.chip(row, id, label, style.patch(BOLD));
        row = after(row, width(label) + 1);
    }
    ui.ruler(after(row, 1), player);
}

fn one_row(ui: &mut Ui<'_, '_, '_>, area: Rect, player: &PlayerView) {
    let icon = state_icon(ui, player);
    ui.chip(
        area,
        CommandId::Player,
        icon,
        ui.styles.raised.patch(ui.styles.accent).patch(BOLD),
    );
    let row = after(area, width(icon) + 1);
    let duration = player.info.duration;
    if area.width >= ONE_ROW_BAR_COLS {
        let source = source_label(ui, player, false);
        let source_style = if player.streaming {
            ui.styles.warn
        } else {
            ui.styles.muted
        };
        let rest = left_of(row, row.width.saturating_sub(width(&source) + 1));
        ui.label(right_of(row, width(&source)), &source, source_style);
        let ruler = ruler_cols(player, rest.width.saturating_sub(width(&player.title) + 4));
        ui.ruler(left_of(rest, ruler), player);
        ui.label(after(rest, ruler + 2), &player.title, ui.styles.raised);
    } else {
        let time = duration.map_or_else(
            || time_label(player.position),
            |duration| format!("{}/{}", time_label(player.position), time_label(duration)),
        );
        ui.label(row, &time, ui.styles.raised);
        ui.label(after(row, width(&time) + 1), &player.surah, ui.styles.muted);
    }
}

/// Width of the time, seek bar and duration in the one-row dock: a bar of 6 to 30 cells.
fn ruler_cols(player: &PlayerView, available: u16) -> u16 {
    let Some(duration) = player.info.duration else {
        return width(&time_label(player.position));
    };
    let times = width(&time_label(duration)) * 2 + 4;
    times + available.saturating_sub(times).clamp(8, 32)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ratatui::{Terminal, backend::TestBackend};
    use saleh_reader::SurahId;
    use tempfile::tempdir;

    use super::{Idle, draw};
    use crate::audio_library::PlaybackRecord;
    use crate::editions::Library;
    use crate::playback::SeekInfo;
    use crate::tui::commands::{CommandContext, Keymap};
    use crate::tui::messages::{Language, Messages};
    use crate::tui::player::PlayerView;
    use crate::tui::sections::{Page, quran::Home};
    use crate::tui::theme::{ColorLevel, Theme};
    use crate::tui::ui::{Ui, VerseLayout};

    fn render(width: u16, rows: u16, player: Option<&PlayerView>, idle: &Idle<'_>) -> TestBackend {
        let profile = tempdir().unwrap();
        let page = Page::Home(Box::new(
            Home::load(&Library::new(profile.path().to_owned()), profile.path()).unwrap(),
        ));
        let context = CommandContext::new(&page, None, None, player.is_some(), true, true);
        let messages = Messages::new(Language::Id);
        let layout = VerseLayout::new(false);
        let styles = Theme::default().styles(ColorLevel::TrueColor);
        let keymap = Keymap::default();
        let mut terminal = Terminal::new(TestBackend::new(width, rows)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                let mut ui = Ui::new(frame, &messages, &layout, &styles);
                draw(&mut ui, area, player, idle, None, &context, &keymap);
            })
            .unwrap();
        terminal.backend().clone()
    }

    fn record() -> PlaybackRecord {
        PlaybackRecord {
            provider: "mp3quran".into(),
            item: "husary".into(),
            surah: SurahId::try_from(1).unwrap(),
            digest: "0".into(),
            reciter: "Husary".into(),
            streaming: false,
        }
    }

    fn player(paused: bool, streaming: bool) -> PlayerView {
        PlayerView {
            session: 1,
            position: Duration::from_secs(23),
            preview: None,
            info: SeekInfo {
                seekable: true,
                duration: Some(Duration::from_secs(57)),
            },
            paused,
            streaming,
            title: "Al-Fatihah · Husary".into(),
            surah: "Al-Fatihah".into(),
            ayah: Some(4),
        }
    }

    #[test]
    fn idle_dock_offers_the_last_recitation_while_it_fits() {
        let record = record();
        let history = Idle {
            record: Some(&record),
            position: Some(Duration::from_secs(12)),
        };
        let empty = Idle {
            record: None,
            position: None,
        };
        for width in [120, 80, 50, 28] {
            insta::assert_snapshot!(
                format!("dock_idle_{width}"),
                render(width, 1, None, &history)
            );
        }
        insta::assert_snapshot!("dock_idle_empty_80", render(80, 1, None, &empty));
    }

    #[test]
    fn playing_dock_shows_the_recording_ayah_source_and_controls() {
        let idle = Idle {
            record: None,
            position: None,
        };
        for (width, rows) in [(120, 2), (80, 2), (28, 2), (80, 1), (50, 1), (28, 1)] {
            insta::assert_snapshot!(
                format!("dock_playing_{width}x{rows}"),
                render(width, rows, Some(&player(false, false)), &idle)
            );
        }
        insta::assert_snapshot!(
            "dock_paused_stream_80x2",
            render(80, 2, Some(&player(true, true)), &idle)
        );
    }
}
