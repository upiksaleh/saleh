use std::borrow::Cow;
use std::time::Duration;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::interaction::{Action, Focus, FrameMap, ListCursor, RowId, Scroll, SeekBar, TextAnchor};
use super::messages::Messages;
use super::text::VerseLayout;

const BACKGROUND: Color = Color::Rgb(20, 28, 25);
const FOREGROUND: Color = Color::Rgb(235, 230, 213);
pub(super) const BASE: Style = Style::new().fg(FOREGROUND).bg(BACKGROUND);
pub(super) const SURFACE: Style = Style::new().fg(FOREGROUND).bg(Color::Rgb(36, 49, 42));
pub(super) const MUTED: Style = Style::new().fg(Color::Rgb(181, 190, 171));
pub(super) const ACCENT: Style = Style::new().fg(Color::Rgb(234, 201, 130));
pub(super) const BORDER: Style = Style::new().fg(Color::Rgb(93, 117, 101));
pub(super) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const SELECTED: Style = Style::new().fg(FOREGROUND).bg(Color::Rgb(47, 76, 61));
const PRIMARY: Style = Style::new()
    .fg(BACKGROUND)
    .bg(Color::Rgb(234, 201, 130))
    .add_modifier(Modifier::BOLD);

pub(super) struct Button<'a> {
    pub action: Action,
    pub label: Cow<'a, str>,
    pub style: Style,
}

impl<'a> Button<'a> {
    pub fn new(action: Action, label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            action,
            label: label.into(),
            style: SURFACE,
        }
    }

    pub fn primary(self) -> Self {
        Self {
            style: PRIMARY,
            ..self
        }
    }

    pub fn current(self) -> Self {
        Self {
            style: SELECTED.add_modifier(Modifier::UNDERLINED),
            ..self
        }
    }

    pub fn width(&self) -> u16 {
        width(&self.label).saturating_add(2)
    }
}

pub(super) struct ListRow {
    pub id: RowId,
    pub label: String,
    pub hint: String,
}

impl ListRow {
    pub fn new(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            hint: String::new(),
        }
    }

    pub fn hint(self, hint: impl Into<String>) -> Self {
        Self {
            hint: hint.into(),
            ..self
        }
    }
}

enum Mark {
    Brackets,
    Panel,
}

pub(super) struct Ui<'f, 'b, 'a> {
    pub frame: &'f mut Frame<'b>,
    pub messages: &'a Messages,
    pub layout: &'a VerseLayout,
    map: FrameMap,
    marks: Vec<(Focus, Rect, Mark)>,
}

impl<'f, 'b, 'a> Ui<'f, 'b, 'a> {
    pub fn new(frame: &'f mut Frame<'b>, messages: &'a Messages, layout: &'a VerseLayout) -> Self {
        let mut map = FrameMap::default();
        map.area = frame.area();
        Self {
            frame,
            messages,
            layout,
            map,
            marks: Vec::new(),
        }
    }

    pub fn finish(mut self, requested: Option<Focus>, preferred: Option<Focus>) -> FrameMap {
        self.map.order_focus();
        let focus = self.map.focus(requested, preferred);
        for (control, area, mark) in self.marks {
            if Some(control) != focus {
                continue;
            }
            let buffer = self.frame.buffer_mut();
            match mark {
                Mark::Panel => {
                    buffer[(area.x, area.y)].set_symbol(">").set_style(ACCENT);
                }
                Mark::Brackets => {
                    buffer[(area.x, area.y)].set_symbol("{").set_style(BOLD);
                    buffer[(area.right() - 1, area.y)]
                        .set_symbol("}")
                        .set_style(BOLD);
                }
            }
        }
        self.map
    }

    pub fn background(&mut self, area: Rect, style: Style) {
        self.frame
            .render_widget(Block::default().style(style), area);
    }

    pub fn modal(&mut self, area: Rect, title: &str) -> Rect {
        self.map = FrameMap::default();
        self.map.area = self.frame.area();
        self.marks.clear();
        self.frame.render_widget(Clear, area);
        let title_budget = area.width.saturating_sub(4);
        let block = Block::default()
            .title(Line::styled(
                format!(" {} ", shorten(title, title_budget)),
                ACCENT.patch(BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(BORDER)
            .style(BASE);
        let inner = block.inner(area);
        self.frame.render_widget(block, area);
        inner
    }

    pub fn label(&mut self, area: Rect, text: &str, style: Style) {
        if !area.is_empty() {
            self.frame
                .render_widget(Line::styled(shorten(text, area.width), style), top(area, 1));
        }
    }

    pub fn paired(&mut self, area: Rect, left: &str, right: &str, style: Style) {
        let right_width = width(right);
        if right_width > 0 && right_width <= area.width.saturating_sub(3) {
            self.label(left_of(area, area.width - right_width - 2), left, style);
            self.label(right_of(area, right_width), right, MUTED);
        } else {
            self.label(area, left, style);
        }
    }

    pub fn paragraph(&mut self, area: Rect, text: &str, style: Style) {
        let lines = self.layout.lines(text, area.width, false);
        self.frame
            .render_widget(Paragraph::new(lines).style(style), area);
    }

    pub fn rule(&mut self, area: Rect) {
        self.label(area, &"─".repeat(usize::from(area.width)), BORDER);
    }

    pub fn divider(&mut self, area: Rect) {
        for y in area.top()..area.bottom() {
            self.label(Rect::new(area.x, y, 1, 1), "│", BORDER);
        }
    }

    pub fn button(&mut self, area: Rect, button: &Button<'_>) -> u16 {
        let cols = button.width().min(area.width);
        if cols < 3 || area.is_empty() {
            return 0;
        }
        let area = top(left_of(area, cols), 1);
        self.label(
            area,
            &format!("[{}]", shorten(&button.label, cols - 2)),
            button.style,
        );
        let focus = Focus::Button(button.action);
        self.map.control(area, focus);
        self.marks.push((focus, area, Mark::Brackets));
        cols
    }

    pub fn buttons(&mut self, area: Rect, buttons: &[Button<'_>]) {
        for (index, x, y) in button_positions(area.width, buttons) {
            if y >= area.height {
                break;
            }
            self.button(
                Rect::new(area.x + x, area.y + y, area.width - x, 1),
                &buttons[index],
            );
        }
    }

    pub fn panel_title(&mut self, area: Rect, title: &str, focus: Focus, enabled: bool) {
        self.label(area, &format!("  {title}"), BOLD);
        if enabled && !area.is_empty() {
            self.map.add_focus(area, focus);
            self.map.scroll_area(area, focus);
            self.marks.push((focus, area, Mark::Panel));
        }
    }

    pub fn input(&mut self, area: Rect, text: &str, placeholder: &str) {
        if area.width < 3 || area.is_empty() {
            return;
        }
        self.background(area, SURFACE);
        let content = if text.is_empty() {
            shorten(placeholder, area.width - 2).into_owned()
        } else {
            input_tail(text, area.width - 2)
        };
        let left = format!("[{content}");
        self.label(area, &left, if text.is_empty() { MUTED } else { SURFACE });
        self.label(right_of(area, 1), "]", SURFACE);
        self.map.control(area, Focus::Input);
        self.marks.push((Focus::Input, area, Mark::Brackets));
    }

    pub fn list(
        &mut self,
        area: Rect,
        cursor: &mut ListCursor,
        len: usize,
        enabled: bool,
        row: impl Fn(usize) -> ListRow,
    ) {
        let visible = cursor.visible(len, area.height);
        let cols = area
            .width
            .saturating_sub(u16::from(len > usize::from(area.height)));
        for (y, index) in (area.y..).zip(visible.clone()) {
            let row = row(index);
            let selected = Some(index) == cursor.selected();
            let row_area = Rect::new(area.x, y, cols, 1);
            let style = if selected { SELECTED } else { BASE };
            let prefix = if selected { "›  " } else { "   " };
            self.background(row_area, style);
            self.paired(
                row_area,
                &format!("{prefix}{}", row.label),
                &row.hint,
                style,
            );
            if enabled {
                self.map.row(row_area, row.id);
            }
        }
        self.scrollbar(area, len, visible.start);
        if enabled {
            // The list title has the focus mark. The content rectangle handles wheel input.
            self.map.scroll_area(area, Focus::List);
        }
    }

    pub fn scrolled(
        &mut self,
        area: Rect,
        lines: Vec<(TextAnchor, Line<'static>)>,
        scroll: &mut Scroll,
    ) {
        let count = lines.len();
        let visible = scroll.visible(
            lines.iter().map(|(anchor, _)| *anchor).collect(),
            area.height,
        );
        self.scrollbar(area, count, visible.start);
        let body = left_of(area, area.width.saturating_sub(1));
        let paragraph = Paragraph::new(
            lines
                .into_iter()
                .skip(visible.start)
                .take(visible.len())
                .map(|(_, line)| line)
                .collect::<Vec<_>>(),
        );
        self.frame.render_widget(paragraph, body);
        self.map.control(body, Focus::Text);
        self.map.scroll_area(area, Focus::Text);
    }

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

    fn scrollbar(&mut self, area: Rect, count: usize, first: usize) {
        let height = usize::from(area.height);
        if count <= height || area.height < 2 || area.width < 2 {
            return;
        }
        let mut state = ScrollbarState::new(count.saturating_sub(height) + 1)
            .position(first)
            .viewport_content_length(height);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some("│"))
            .track_style(BORDER)
            .thumb_symbol("┃")
            .thumb_style(MUTED);
        self.frame
            .render_stateful_widget(scrollbar, area, &mut state);
    }
}

fn button_positions<'a>(
    cols: u16,
    buttons: &'a [Button<'_>],
) -> impl Iterator<Item = (usize, u16, u16)> + 'a {
    let (mut x, mut y) = (0, 0);
    buttons.iter().enumerate().map(move |(index, button)| {
        let width = button.width().min(cols);
        if x > 0 && width > cols.saturating_sub(x) {
            x = 0;
            y += 1;
        }
        let position = (index, x, y);
        x = x.saturating_add(width.saturating_add(1));
        position
    })
}

pub(super) fn button_rows(cols: u16, buttons: &[Button<'_>]) -> u16 {
    button_positions(cols, buttons)
        .last()
        .map_or(0, |(_, _, row)| row + 1)
}

pub(super) fn width(text: &str) -> u16 {
    text.width().try_into().unwrap_or(u16::MAX)
}

pub(super) fn shorten(text: &str, available: u16) -> Cow<'_, str> {
    let text = text.split(['\r', '\n']).next().unwrap_or_default();
    if width(text) <= available {
        return Cow::Borrowed(text);
    }
    if available == 0 {
        return Cow::Borrowed("");
    }
    let mut length = 0;
    let mut end = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        length += grapheme.width();
        if length >= usize::from(available) {
            break;
        }
        end = index + grapheme.len();
    }
    Cow::Owned(format!("{}…", &text[..end]))
}

fn input_tail(text: &str, cols: u16) -> String {
    let mut used = 1;
    let mut start = text.len();
    for (index, grapheme) in text.grapheme_indices(true).rev() {
        used += grapheme.width();
        if used > usize::from(cols) {
            break;
        }
        start = index;
    }
    format!("{}▏", &text[start..])
}

pub(super) fn top(area: Rect, height: u16) -> Rect {
    Rect {
        height: height.min(area.height),
        ..area
    }
}

pub(super) fn below(area: Rect, height: u16) -> Rect {
    let height = height.min(area.height);
    Rect {
        y: area.y + height,
        height: area.height - height,
        ..area
    }
}

pub(super) fn bottom(area: Rect, height: u16) -> Rect {
    below(area, area.height.saturating_sub(height))
}

pub(super) fn above(area: Rect, height: u16) -> Rect {
    top(area, area.height.saturating_sub(height))
}

pub(super) fn left_of(area: Rect, width: u16) -> Rect {
    Rect {
        width: width.min(area.width),
        ..area
    }
}

pub(super) fn after(area: Rect, width: u16) -> Rect {
    let width = width.min(area.width);
    Rect {
        x: area.x + width,
        width: area.width - width,
        ..area
    }
}

pub(super) fn right_of(area: Rect, width: u16) -> Rect {
    after(area, area.width.saturating_sub(width))
}

pub(super) fn inset_x(area: Rect, margin: u16) -> Rect {
    left_of(after(area, margin), area.width.saturating_sub(margin * 2))
}

pub(super) fn centered(area: Rect, width: u16) -> Rect {
    let width = width.min(area.width);
    left_of(after(area, (area.width - width) / 2), width)
}
