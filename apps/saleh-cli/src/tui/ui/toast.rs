use std::time::{Duration, Instant};

use ratatui::{
    Frame,
    layout::Rect,
    widgets::{Block, Clear, Padding, Paragraph},
};

use crate::tui::theme::Styles;

use super::{
    VerseLayout,
    layout::{right_of, top},
    text_view::widest_line,
};

const LIFETIME: Duration = Duration::from_secs(3);
const MAX_COLS: u16 = 48;
const MAX_ROWS: u16 = 3;

pub(in crate::tui) struct Toast {
    pub text: String,
    expires: Instant,
}

impl Toast {
    pub fn new(text: String, now: Instant) -> Self {
        Self {
            text,
            expires: now + LIFETIME,
        }
    }

    pub fn expired(&self, now: Instant) -> bool {
        now >= self.expires
    }
}

pub(in crate::tui) fn draw(
    frame: &mut Frame,
    area: Rect,
    text: &str,
    layout: &VerseLayout,
    styles: &Styles,
) -> Rect {
    let cols = widest_line(text)
        .saturating_add(2)
        .min(MAX_COLS)
        .min(area.width);
    let lines = layout.lines(text, cols.saturating_sub(2), false);
    let rows = lines.len().min(usize::from(MAX_ROWS)) as u16;
    let area = right_of(top(area, rows), cols);
    let style = if styles.flat {
        styles.accent.patch(styles.selected)
    } else {
        styles.raised.patch(styles.accent)
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines)
            .block(Block::new().padding(Padding::horizontal(1)))
            .style(style),
        area,
    );
    area
}
