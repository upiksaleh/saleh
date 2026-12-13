use std::time::{Duration, Instant};

use ratatui::layout::{Position, Rect};
use saleh_reader::SurahId;

use super::commands::{Category, CommandId};
use super::sections::settings_page::SettingId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Focus {
    Button(CommandId),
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
    /// A catalog the user added, or `None` for MP3Quran search.
    Catalog(Option<String>),
    CatalogSection(Option<String>),
    Entry(String),
    /// A track in the play queue, by position.
    Queued(usize),
    /// An item of a catalog collection, by position.
    Item(usize),
    Palette(usize),
    Setting(SettingId),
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MenuTarget {
    Category(Category),
    Command(CommandId),
    Panel,
}

#[derive(Default)]
pub(super) struct FrameMap {
    pub area: Rect,
    covered: Rect,
    focus_order: Vec<(Position, Focus)>,
    hits: Vec<(Rect, Target)>,
    scroll_areas: Vec<(Rect, Focus)>,
    menu_hits: Vec<(Rect, MenuTarget)>,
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

    pub fn row_area(&self, row: &RowId) -> Option<Rect> {
        self.rows().find_map(|(area, target)| {
            matches!(target, Target::Row(id) if id == row).then_some(*area)
        })
    }

    pub fn panel_area(&self, focus: Focus) -> Option<Rect> {
        self.scroll_areas
            .iter()
            .find_map(|&(area, panel)| (panel == focus).then_some(area))
    }

    pub fn menu_target(&mut self, area: Rect, target: MenuTarget) {
        self.menu_hits.push((area, target));
    }

    pub fn menu_at(&self, pos: Position) -> Option<MenuTarget> {
        self.menu_hits
            .iter()
            .rev()
            .find_map(|(area, target)| area.contains(pos).then_some(*target))
    }

    pub fn clear_menu(&mut self) {
        self.menu_hits.clear();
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
        if self.covered.contains(pos) {
            return None;
        }
        self.hits
            .iter()
            .rev()
            .find(|(area, _)| area.contains(pos))
            .map(|(_, target)| target)
    }

    pub fn panel_at(&self, pos: Position) -> Option<Focus> {
        if self.covered.contains(pos) {
            return None;
        }
        self.scroll_areas
            .iter()
            .rev()
            .find(|(area, _)| area.contains(pos))
            .map(|(_, panel)| *panel)
    }

    pub fn cover(&mut self, area: Rect) {
        self.covered = area;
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
        if previous.area != current.area
            || previous.covered != current.covered
            || !previous.rows().eq(current.rows())
        {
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
