use ratatui::layout::Rect;

pub(in crate::tui) fn top(area: Rect, height: u16) -> Rect {
    Rect {
        height: height.min(area.height),
        ..area
    }
}

pub(in crate::tui) fn below(area: Rect, height: u16) -> Rect {
    let height = height.min(area.height);
    Rect {
        y: area.y + height,
        height: area.height - height,
        ..area
    }
}

pub(in crate::tui) fn bottom(area: Rect, height: u16) -> Rect {
    below(area, area.height.saturating_sub(height))
}

pub(in crate::tui) fn above(area: Rect, height: u16) -> Rect {
    top(area, area.height.saturating_sub(height))
}

pub(in crate::tui) fn left_of(area: Rect, width: u16) -> Rect {
    Rect {
        width: width.min(area.width),
        ..area
    }
}

pub(in crate::tui) fn after(area: Rect, width: u16) -> Rect {
    let width = width.min(area.width);
    Rect {
        x: area.x + width,
        width: area.width - width,
        ..area
    }
}

pub(in crate::tui) fn right_of(area: Rect, width: u16) -> Rect {
    after(area, area.width.saturating_sub(width))
}

pub(in crate::tui) fn inset_x(area: Rect, margin: u16) -> Rect {
    left_of(after(area, margin), area.width.saturating_sub(margin * 2))
}

pub(in crate::tui) fn centered(area: Rect, width: u16) -> Rect {
    let width = width.min(area.width);
    left_of(after(area, (area.width - width) / 2), width)
}
