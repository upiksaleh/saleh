use std::time::Duration;

use ratatui::layout::Rect;

use crate::tui::hit::{Focus, SeekBar};
use crate::tui::theme::tokens::ACCENT;

use super::{Mark, Ui, layout::inset_x};

impl Ui<'_, '_, '_> {
    pub fn seek_bar(&mut self, area: Rect, session: u64, duration: Duration, position: Duration) {
        if area.width < 5 || area.is_empty() {
            return;
        }
        let track = inset_x(area, 1);
        let progress = (position.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0);
        let thumb = (f64::from(track.width - 1) * progress).round() as usize;
        let line = format!(
            "[{}●{}]",
            "━".repeat(thumb),
            "─".repeat(usize::from(track.width) - thumb - 1),
        );
        self.label(area, &line, ACCENT);
        self.map.seek_bar(SeekBar {
            area: track,
            session,
            duration,
        });
        self.marks.push((Focus::Seek, area, Mark::Brackets));
    }
}
