use std::ops::Range;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use ratatui::layout::{Position, Rect};
use saleh_reader::SurahId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Menu,
    Library,
    Listen,
    ListenToSelection,
    Bookmarks,
    Help,
    Quit,
    Back,
    Primary,
    Filter,
    Refresh,
    Editions,
    Translations,
    Ayahs,
    Jump,
    Previous,
    Next,
    ReaderActions,
    Bookmark,
    Sources,
    Copy,
    Details,
    Catalog,
    Restart,
    Download,
    Player,
    Toggle,
    Time,
    Credit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Focus {
    Button(Action),
    List,
    Text,
    Input,
    Seek,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum RowId {
    Surah(SurahId),
    Ayah(u16),
    Edition(Option<i64>),
    Bookmark(String),
    Recording(SurahId, Option<i64>, String),
    Reciter(String),
    Set(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SeekBar {
    pub area: Rect,
    pub session: u64,
    pub duration: Duration,
}

impl SeekBar {
    pub fn time_at(self, column: u16) -> Duration {
        let last = self.area.width - 1;
        let cell = column.saturating_sub(self.area.x).min(last);
        match cell {
            0 => Duration::ZERO,
            n if n == last => self.duration,
            n => self.duration.mul_f64(f64::from(n) / f64::from(last)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Target {
    Control(Focus),
    Row(RowId),
    Seek(SeekBar),
}

#[derive(Default)]
pub(super) struct FrameMap {
    pub area: Rect,
    focus_order: Vec<(Position, Focus)>,
    hits: Vec<(Rect, Target)>,
    scroll_areas: Vec<(Rect, Focus)>,
}

impl FrameMap {
    pub fn add_focus(&mut self, area: Rect, focus: Focus) {
        if !self.has_focus(focus) {
            self.focus_order
                .push((Position::new(area.x, area.y), focus));
        }
    }

    pub fn order_focus(&mut self) {
        self.focus_order
            .sort_by_key(|(point, _)| (point.y, point.x));
    }

    fn has_focus(&self, focus: Focus) -> bool {
        self.focus_order.iter().any(|(_, other)| *other == focus)
    }

    pub fn control(&mut self, area: Rect, focus: Focus) {
        if !area.is_empty() {
            self.add_focus(area, focus);
            self.hits.push((area, Target::Control(focus)));
        }
    }

    pub fn row(&mut self, area: Rect, id: RowId) {
        self.hits.push((area, Target::Row(id)));
    }

    pub fn scroll_area(&mut self, area: Rect, focus: Focus) {
        if !area.is_empty() {
            self.scroll_areas.push((area, focus));
        }
    }

    pub fn seek_bar(&mut self, bar: SeekBar) {
        self.add_focus(bar.area, Focus::Seek);
        self.hits.push((bar.area, Target::Seek(bar)));
    }

    pub fn hit(&self, pos: Position) -> Option<&Target> {
        self.hits
            .iter()
            .rev()
            .find(|(area, _)| area.contains(pos))
            .map(|(_, target)| target)
    }

    pub fn panel_at(&self, pos: Position) -> Option<Focus> {
        self.scroll_areas
            .iter()
            .rev()
            .find(|(area, _)| area.contains(pos))
            .map(|(_, panel)| *panel)
    }

    pub fn focus(&self, requested: Option<Focus>, preferred: Option<Focus>) -> Option<Focus> {
        requested
            .filter(|f| self.has_focus(*f))
            .or_else(|| preferred.filter(|f| self.has_focus(*f)))
            .or_else(|| self.focus_order.first().map(|&(_, focus)| focus))
    }

    pub fn tab(&self, current: Option<Focus>, reverse: bool) -> Option<Focus> {
        let len = self.focus_order.len();
        let index = self
            .focus_order
            .iter()
            .position(|&(_, focus)| Some(focus) == current);
        match index {
            Some(i) if reverse => Some(self.focus_order[(i + len - 1) % len]),
            Some(i) => Some(self.focus_order[(i + 1) % len]),
            None if reverse => self.focus_order.last().copied(),
            None => self.focus_order.first().copied(),
        }
        .map(|(_, focus)| focus)
    }

    fn rows(&self) -> impl Iterator<Item = &(Rect, Target)> {
        self.hits
            .iter()
            .filter(|(_, target)| matches!(target, Target::Row(_)))
    }

    pub fn seek(&self) -> Option<SeekBar> {
        self.hits.iter().find_map(|(_, target)| match target {
            Target::Seek(bar) => Some(*bar),
            _ => None,
        })
    }
}

#[derive(Default)]
pub(super) struct Pointer {
    pressed_row: Option<(RowId, u16)>,
    last_click: Option<(RowId, u16, Instant)>,
    drag: Option<(SeekBar, Duration)>,
}

impl Pointer {
    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    pub fn redraw(&mut self, previous: &FrameMap, current: &FrameMap) {
        if previous.area != current.area || !previous.rows().eq(current.rows()) {
            self.pressed_row = None;
            self.last_click = None;
        }
        if self
            .drag
            .is_some_and(|(bar, _)| Some(bar) != current.seek())
        {
            self.drag = None;
        }
    }

    pub fn row_down(&mut self, row: RowId, y: u16) {
        self.drag = None;
        self.pressed_row = Some((row, y));
    }

    pub fn row_up(&mut self, row: Option<&Target>, y: u16, now: Instant) -> bool {
        let last_click = self.last_click.take();
        let Some((pressed, start_y)) = self.pressed_row.take() else {
            return false;
        };
        if start_y != y || !matches!(row, Some(Target::Row(id)) if id == &pressed) {
            return false;
        }
        if last_click.is_some_and(|(id, row, time)| {
            id == pressed
                && row == y
                && now.saturating_duration_since(time) <= Duration::from_millis(400)
        }) {
            return true;
        }
        self.last_click = Some((pressed, y, now));
        false
    }

    pub fn start_drag(&mut self, bar: SeekBar, column: u16) {
        self.cancel();
        self.drag = Some((bar, bar.time_at(column)));
    }

    pub fn drag(&mut self, column: u16) {
        self.pressed_row = None;
        self.last_click = None;
        if let Some((bar, target)) = &mut self.drag {
            *target = bar.time_at(column);
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn preview(&self) -> Option<Duration> {
        self.drag.map(|(_, target)| target)
    }

    pub fn release(&mut self, column: u16) -> Option<(u64, Duration)> {
        let (bar, _) = self.drag.take()?;
        Some((bar.session, bar.time_at(column)))
    }
}

#[derive(Clone)]
pub(super) struct Layer<T> {
    pub content: T,
    pub focus: Option<Focus>,
}

impl<T> Layer<T> {
    pub fn new(content: T) -> Self {
        Self {
            content,
            focus: None,
        }
    }
}

#[derive(Clone)]
pub(super) struct ListCursor {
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
            if let Some(selected) = self.selected {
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

pub(super) type TextAnchor = (usize, usize);

#[derive(Default)]
pub(super) struct Scroll {
    anchor: TextAnchor,
    lines: Vec<TextAnchor>,
    first: usize,
    height: usize,
}

impl Scroll {
    pub fn visible(&mut self, lines: Vec<TextAnchor>, height: u16) -> Range<usize> {
        self.height = usize::from(height);
        self.first = lines
            .partition_point(|&line| line <= self.anchor)
            .saturating_sub(1)
            .min(lines.len().saturating_sub(self.height));
        self.lines = lines;
        self.first..(self.first + self.height).min(self.lines.len())
    }

    pub fn scroll(&mut self, delta: isize) {
        self.scroll_to(self.first.saturating_add_signed(delta));
    }

    pub fn navigate(&mut self, key: KeyCode, arrows: bool) {
        let page = self.height.max(1) as isize;
        match key {
            KeyCode::PageUp => self.scroll(-page),
            KeyCode::PageDown => self.scroll(page),
            KeyCode::Up if arrows => self.scroll(-1),
            KeyCode::Down if arrows => self.scroll(1),
            KeyCode::Home if arrows => self.scroll_to(0),
            KeyCode::End if arrows => self.scroll_to(usize::MAX),
            _ => (),
        }
    }

    fn scroll_to(&mut self, index: usize) {
        let first = index.min(self.lines.len().saturating_sub(self.height));
        if let Some(&anchor) = self.lines.get(first) {
            self.anchor = anchor;
            self.first = first;
        }
    }
}
