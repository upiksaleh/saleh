use ratatui::layout::Rect;

use crate::tui::ui::layout::{above, below, bottom, inset_x, top};

const MIN_WIDTH: u16 = 28;
const MIN_HEIGHT: u16 = 12;

pub(in crate::tui) fn supports(area: Rect) -> bool {
    area.width >= MIN_WIDTH && area.height >= MIN_HEIGHT
}

pub(super) struct Layout {
    pub shell: Rect,
    pub chrome: Rect,
    pub content: Rect,
    pub dock: Rect,
    pub hints: Rect,
    pub wide: bool,
}

impl Layout {
    pub fn new(area: Rect, dock_height: u16, flat: bool, has_notice: bool) -> Self {
        let wide = area.width >= 96 && area.height >= 18;
        let full = area.width >= 60;
        let shell = inset_x(area, if full { 2 } else { 1 });
        let chrome = top(shell, 1 + u16::from(flat && area.height >= 24));
        let hints = bottom(shell, u16::from(area.height >= 16 || has_notice));
        let content = above(below(shell, chrome.height), hints.height + dock_height);
        let dock = above(bottom(shell, hints.height + dock_height), hints.height);
        Self {
            shell,
            chrome,
            content,
            dock,
            hints,
            wide,
        }
    }
}
