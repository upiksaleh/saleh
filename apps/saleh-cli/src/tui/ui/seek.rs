use std::time::Duration;

use ratatui::layout::Rect;

use crate::tui::hit::{Focus, SeekBar};
use crate::tui::player::{PlayerView, time_label};

use super::{
    Mark, Ui,
    layout::{after, inset_x, left_of, right_of},
    text_view::width,
};

const PREVIEW_COLS: u16 = 2;
const MIN_BAR_COLS: u16 = 5;
const PREFERRED_BAR_COLS: u16 = 18;

pub(in crate::tui) fn ruler_width(player: &PlayerView) -> u16 {
    let Some(duration) = player.info.duration else {
        return width(&time_label(player.position));
    };
    let total = width(&time_label(duration));
    if player.info.seekable {
        total * 2 + PREVIEW_COLS + 2 + PREFERRED_BAR_COLS
    } else {
        total + width(&time_label(player.position)) + 3
    }
}

impl Ui<'_, '_, '_> {
    pub fn ruler(&mut self, area: Rect, player: &PlayerView) {
        let shown = player.preview.unwrap_or(player.position);
        let time = time_label(shown);
        let elapsed = if player.preview.is_some() {
            format!("→ {time}")
        } else {
            time.clone()
        };
        let Some(duration) = player.info.duration else {
            self.label(area, &elapsed, self.styles.accent);
            return;
        };
        let total = time_label(duration);
        let total_cols = width(&total);
        // Keep the track in the same cells as the number of elapsed digits changes.
        let cols = total_cols.max(width(&time)) + PREVIEW_COLS;
        if !player.info.seekable || area.width < cols + total_cols + 2 + MIN_BAR_COLS {
            self.label(area, &format!("{elapsed} / {total}"), self.styles.accent);
            return;
        }
        self.label(left_of(area, cols), &elapsed, self.styles.accent);
        self.label(right_of(area, total_cols), &total, self.styles.muted);
        let track = after(left_of(area, area.width - total_cols - 1), cols + 1);
        self.seek_bar(track, player.session, duration, shown);
    }

    fn seek_bar(&mut self, area: Rect, session: u64, duration: Duration, position: Duration) {
        if area.width < MIN_BAR_COLS || area.is_empty() {
            return;
        }
        let track = inset_x(area, 1);
        let progress = if duration.is_zero() {
            0.0
        } else {
            position.min(duration).as_secs_f64() / duration.as_secs_f64()
        };
        let thumb = (f64::from(track.width - 1) * progress).round() as usize;
        let (open, close) = self.edges();
        self.label(left_of(area, 1), open, self.styles.muted);
        self.label(
            after(area, 1),
            &format!(
                "{}{}",
                self.styles.icons.track.repeat(thumb),
                self.styles.icons.thumb
            ),
            self.styles.accent,
        );
        self.label(
            after(area, 2 + thumb as u16),
            &"─".repeat(usize::from(track.width) - thumb - 1),
            self.styles.line,
        );
        self.label(right_of(area, 1), close, self.styles.muted);
        self.map.seek_bar(SeekBar {
            area: track,
            session,
            duration,
        });
        self.marks.push((Focus::Seek, area, Mark::Brackets));
    }
}
