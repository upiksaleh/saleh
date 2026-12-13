use std::ops::Range;

use crossterm::event::KeyCode;
use ratatui::{
    layout::Rect,
    style::Style,
    widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::tui::hit::{Focus, RowId};

use super::{Ui, text_view::width};

/// Cursor cell plus two spaces of padding before every row label.
const PREFIX_COLS: u16 = 3;

#[derive(Clone)]
pub(in crate::tui) struct ListCursor {
    selected: Option<usize>,
    first: usize,
    height: usize,
    reveal: bool,
}

impl ListCursor {
    pub fn new(selected: Option<usize>) -> Self {
        Self {
            selected,
            first: 0,
            height: 0,
            reveal: true,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index;
        self.reveal = true;
    }

    pub fn visible(&mut self, len: usize, height: u16) -> Range<usize> {
        let height = usize::from(height);
        let old = self.first..self.first + self.height;
        let keep_visible = self.height != height
            && self
                .selected
                .is_some_and(|selected| old.contains(&selected));
        self.height = height;
        self.first = self.first.min(len.saturating_sub(height));
        if height > 0 && (self.reveal || keep_visible) {
            if let Some(selected) = self.selected.filter(|&selected| selected < len) {
                self.first = self
                    .first
                    .clamp((selected + 1).saturating_sub(height), selected);
            }
            self.reveal = false;
        }
        self.first..(self.first + height).min(len)
    }

    pub fn scroll(&mut self, len: usize, delta: isize) {
        self.reveal = false;
        self.first = self
            .first
            .saturating_add_signed(delta)
            .min(len.saturating_sub(self.height));
    }

    pub fn navigate(&mut self, len: usize, key: KeyCode) {
        let Some(index) = self.selected.filter(|&index| index < len) else {
            return;
        };
        let last = len - 1;
        let step = self.height.max(1);
        let next = match key {
            KeyCode::Up => index.saturating_sub(1),
            KeyCode::Down => (index + 1).min(last),
            KeyCode::PageUp => index.saturating_sub(step),
            KeyCode::PageDown => (index + step).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return,
        };
        self.select(Some(next));
    }
}

pub(in crate::tui) struct Choices<T> {
    pub rows: Vec<T>,
    pub cursor: ListCursor,
}

impl<T> Choices<T> {
    pub fn new(rows: Vec<T>, selected: Option<usize>) -> Self {
        let selected = selected.or_else(|| (!rows.is_empty()).then_some(0));
        Self {
            rows,
            cursor: ListCursor::new(selected),
        }
    }

    pub fn selected(&self) -> Option<&T> {
        self.cursor.selected().and_then(|i| self.rows.get(i))
    }

    pub fn select(&mut self, matches: impl FnMut(&T) -> bool) -> bool {
        let Some(index) = self.rows.iter().position(matches) else {
            return false;
        };
        self.cursor.select(Some(index));
        true
    }

    pub fn navigate(&mut self, key: KeyCode) {
        self.cursor.navigate(self.rows.len(), key);
    }

    pub fn scroll(&mut self, delta: isize) {
        self.cursor.scroll(self.rows.len(), delta);
    }
}

#[derive(Clone)]
pub(in crate::tui) struct ListRow {
    id: Option<RowId>,
    label: String,
    hint: String,
    /// The hint gives way when the label would not fit beside it.
    minor: bool,
}

impl ListRow {
    pub fn new(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id: Some(id),
            label: label.into(),
            hint: String::new(),
            minor: false,
        }
    }

    pub fn heading(label: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            hint: String::new(),
            minor: false,
        }
    }

    pub fn hint(self, hint: impl Into<String>) -> Self {
        Self {
            hint: hint.into(),
            ..self
        }
    }

    /// Keeps the label whole on a narrow row by dropping the hint, for rows whose name matters more.
    pub fn minor(self) -> Self {
        Self {
            minor: true,
            ..self
        }
    }

    pub fn width(&self) -> u16 {
        let cols = width(&self.label).saturating_add(PREFIX_COLS);
        if self.hint.is_empty() {
            cols
        } else {
            cols.saturating_add(width(&self.hint)).saturating_add(2)
        }
    }
}

impl Ui<'_, '_, '_> {
    pub fn list(
        &mut self,
        area: Rect,
        cursor: &mut ListCursor,
        len: usize,
        enabled: bool,
        row: impl Fn(usize) -> ListRow,
    ) {
        self.list_with(
            area,
            cursor,
            len,
            enabled,
            |ui, row_area, index, selected| {
                let row = row(index);
                let minor_hidden = row.minor && row.width() > row_area.width;
                let Some(id) = row.id else {
                    ui.label(row_area, &row.label, ui.styles.accent);
                    return None;
                };
                let (prefix, label_style, hint_style) = if selected {
                    let style = ui.styles.selected;
                    (ui.styles.icons.cursor, style, style)
                } else {
                    (" ", Style::new(), ui.styles.muted)
                };
                let hint = if minor_hidden { "" } else { row.hint.as_str() };
                ui.paired(
                    row_area,
                    &format!("{prefix}  {}", row.label),
                    hint,
                    label_style,
                    hint_style,
                );
                Some(id)
            },
        );
    }

    /// Draws the visible rows with `draw`, which returns the row's id when it can be chosen.
    /// The selected row's background is painted before `draw` runs.
    pub fn list_with(
        &mut self,
        area: Rect,
        cursor: &mut ListCursor,
        len: usize,
        enabled: bool,
        mut draw: impl FnMut(&mut Self, Rect, usize, bool) -> Option<RowId>,
    ) {
        let visible = cursor.visible(len, area.height);
        let cols = area
            .width
            .saturating_sub(u16::from(len > usize::from(area.height)));
        for (y, index) in (area.y..).zip(visible.clone()) {
            let selected = Some(index) == cursor.selected();
            let row_area = Rect::new(area.x, y, cols, 1);
            if selected {
                self.background(row_area, self.styles.selected);
            }
            let id = draw(self, row_area, index, selected);
            if let Some(id) = id.filter(|_| enabled) {
                self.map.row(row_area, id);
            }
        }
        self.scrollbar(area, len, visible.start);
        if enabled {
            // The list title has the focus mark. The content rectangle handles wheel input.
            self.map.scroll_area(area, Focus::List);
        }
    }

    pub(super) fn scrollbar(&mut self, area: Rect, count: usize, first: usize) {
        let height = usize::from(area.height);
        if count <= height || area.height < 2 || area.width < 2 {
            return;
        }
        // Inside a modal the bar runs on the frame's right edge, whose line is its track.
        // Elsewhere only the thumb shows, as in the design.
        let (area, track) = match self.modal {
            Some(frame) if area.right() + 2 == frame.right() => {
                (Rect::new(frame.right() - 1, area.y, 1, area.height), "│")
            }
            _ => (area, " "),
        };
        let mut state = ScrollbarState::new(count.saturating_sub(height) + 1)
            .position(first)
            .viewport_content_length(height);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some(track))
            .track_style(self.styles.line)
            .thumb_symbol("┃")
            .thumb_style(self.styles.faint);
        self.frame
            .render_stateful_widget(scrollbar, area, &mut state);
    }
}
