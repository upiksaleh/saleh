mod chip;
pub(super) mod dialog;
mod input;
pub(super) mod layout;
pub(super) mod list;
pub(super) mod menu;
mod palette;
pub(super) mod seek;
pub(super) mod text_view;
pub(super) mod toast;

pub(super) use chip::{Button, button_columns, button_rows};
pub(super) use input::edit_input;
pub(super) use text_view::VerseLayout;

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::Block,
};

use super::commands::keymap::display_key;
use super::commands::{CommandContext, CommandId, Keymap};
use super::hit::{Focus, FrameMap};
use super::messages::Messages;
use super::theme::{BOLD, Styles};

use layout::{after, left_of, right_of, top};
use text_view::{shorten, width};

enum Mark {
    Brackets,
    Chip,
    Panel,
}

pub(super) struct Ui<'f, 'b, 'a> {
    pub frame: &'f mut Frame<'b>,
    pub messages: &'a Messages,
    pub layout: &'a VerseLayout,
    pub styles: &'a Styles,
    map: FrameMap,
    marks: Vec<(Focus, Rect, Mark)>,
    /// The open modal's frame, whose right edge doubles as the scrollbar track.
    modal: Option<Rect>,
    /// Looks up the key a button shows beside its label.
    shortcuts: Option<(&'a CommandContext, &'a Keymap)>,
}

impl<'f, 'b, 'a> Ui<'f, 'b, 'a> {
    pub fn new(
        frame: &'f mut Frame<'b>,
        messages: &'a Messages,
        layout: &'a VerseLayout,
        styles: &'a Styles,
    ) -> Self {
        let mut map = FrameMap::default();
        map.area = frame.area();
        Self {
            frame,
            messages,
            layout,
            styles,
            map,
            marks: Vec::new(),
            modal: None,
            shortcuts: None,
        }
    }

    pub fn set_shortcuts(&mut self, context: &'a CommandContext, keymap: &'a Keymap) {
        self.shortcuts = Some((context, keymap));
    }

    /// The key to show on a button for `id`, written as the hint row writes it.
    pub fn shortcut(&self, id: CommandId) -> Option<String> {
        let (context, keymap) = self.shortcuts?;
        // While a key is taken by another layer, such as the filter, show its usual key.
        let key = keymap.menu_key(id, context).or_else(|| {
            id.definition()
                .default_keys
                .first()
                .map(|binding| binding.key)
        })?;
        Some(if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Enter => "⏎".to_owned(),
                KeyCode::Char(' ') => "␣".to_owned(),
                _ => display_key(key),
            }
        } else {
            display_key(key)
        })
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
                    buffer[(area.x, area.y)]
                        .set_symbol(">")
                        .set_style(self.styles.accent);
                }
                // Brackets mark focus only where colour cannot; elsewhere a line does.
                Mark::Brackets if self.styles.monochrome => {
                    buffer[(area.x, area.y)].set_symbol("{").set_style(BOLD);
                    buffer[(area.right() - 1, area.y)]
                        .set_symbol("}")
                        .set_style(BOLD);
                }
                Mark::Brackets => {
                    for x in area.left() + 1..area.right().saturating_sub(1) {
                        buffer[(x, area.y)]
                            .set_style(Style::new().add_modifier(Modifier::UNDERLINED));
                    }
                }
                Mark::Chip => {
                    let focused =
                        Style::new().add_modifier(Modifier::REVERSED | Modifier::UNDERLINED);
                    for x in area.left()..area.right() {
                        buffer[(x, area.y)].set_style(focused);
                    }
                }
            }
        }
        self.map
    }

    /// Edges of an input or seek bar: brackets in monochrome, blank cells otherwise.
    fn edges(&self) -> (&'static str, &'static str) {
        if self.styles.monochrome {
            ("[", "]")
        } else {
            (" ", " ")
        }
    }

    pub fn background(&mut self, area: Rect, style: Style) {
        self.frame
            .render_widget(Block::default().style(style), area);
    }

    pub fn label(&mut self, area: Rect, text: &str, style: Style) {
        if !area.is_empty() {
            self.frame
                .render_widget(Line::styled(shorten(text, area.width), style), top(area, 1));
        }
    }

    pub fn paired(
        &mut self,
        area: Rect,
        left: &str,
        right: &str,
        left_style: Style,
        right_style: Style,
    ) {
        let right_width = width(right);
        if right_width > 0 && right_width <= area.width.saturating_sub(3) {
            self.label(
                left_of(area, area.width - right_width - 2),
                left,
                left_style,
            );
            self.label(right_of(area, right_width), right, right_style);
        } else {
            self.label(area, left, left_style);
        }
    }

    /// One line of Arabic, shaped for the terminal and aligned to the right edge.
    pub fn arabic(&mut self, area: Rect, text: &str, style: Style) {
        if area.is_empty() {
            return;
        }
        if let Some(line) = self.layout.lines(text, area.width, true).into_iter().next() {
            self.frame.render_widget(line.style(style), top(area, 1));
        }
    }

    /// One line that is already laid out, such as a wrapped ayah.
    pub fn line(&mut self, area: Rect, line: Line<'static>, style: Style) {
        if !area.is_empty() {
            self.frame.render_widget(line.style(style), top(area, 1));
        }
    }

    /// Lets a click choose the row, as a list row does.
    pub fn verse_row(&mut self, area: Rect, id: super::hit::RowId) {
        if !area.is_empty() {
            self.map.row(area, id);
        }
    }

    pub fn rule(&mut self, area: Rect) {
        self.label(area, &"─".repeat(usize::from(area.width)), self.styles.line);
    }

    pub fn divider(&mut self, area: Rect) {
        for y in area.top()..area.bottom() {
            self.label(Rect::new(area.x, y, 1, 1), "│", self.styles.line);
        }
    }

    /// Makes a whole row one control that Tab, Enter, and a click reach.
    pub fn row_control(&mut self, area: Rect, focus: Focus) {
        if !area.is_empty() {
            self.map.control(area, focus);
            self.marks.push((focus, area, Mark::Brackets));
        }
    }

    /// Lets Tab and the wheel reach a panel that has no title to carry the focus mark.
    pub fn focus_area(&mut self, area: Rect, focus: Focus) {
        if !area.is_empty() {
            self.map.add_focus(area, focus);
            self.map.scroll_area(area, focus);
        }
    }

    pub fn panel_title(&mut self, area: Rect, title: &str, focus: Focus, enabled: bool) {
        self.label(area, &format!("  {title}"), BOLD);
        if enabled && !area.is_empty() {
            self.map.add_focus(area, focus);
            self.map.scroll_area(area, focus);
            if !title.is_empty() {
                self.marks.push((focus, area, Mark::Panel));
            }
        }
    }

    pub fn split(&mut self, area: Rect, width: u16) -> (Rect, Rect) {
        self.divider(left_of(after(area, width + 1), 1));
        (left_of(area, width), after(area, width + 3))
    }
}
