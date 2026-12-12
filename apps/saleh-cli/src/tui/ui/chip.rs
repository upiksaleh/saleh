use std::borrow::Cow;

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};

use crate::tui::commands::CommandId;
use crate::tui::hit::Focus;
use crate::tui::messages::Messages;
use crate::tui::theme::BOLD;

use super::{
    Mark, Ui,
    layout::{after, inset_x, left_of, right_of, top},
    text_view::width,
};

pub(in crate::tui) struct Button<'a> {
    pub action: CommandId,
    pub label: Cow<'a, str>,
    key: Option<String>,
    kind: ButtonKind,
}

enum ButtonKind {
    Regular,
    Primary,
}

impl<'a> Button<'a> {
    pub fn with_title(action: CommandId, messages: &'a Messages) -> Self {
        Self::new(action, action.definition().title(messages))
    }

    pub fn new(action: CommandId, label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            action,
            label: label.into(),
            key: None,
            kind: ButtonKind::Regular,
        }
    }

    pub fn primary(self) -> Self {
        Self {
            kind: ButtonKind::Primary,
            ..self
        }
    }

    /// Shows the command's key after the label, dimmer than the label itself.
    pub fn key(self, key: Option<String>) -> Self {
        Self { key, ..self }
    }

    pub fn width(&self) -> u16 {
        let key = self
            .key
            .as_deref()
            .map_or(0, |key| width(key).saturating_add(1));
        width(&self.label).saturating_add(key).saturating_add(2)
    }
}

impl Ui<'_, '_, '_> {
    pub fn chip(&mut self, area: Rect, action: CommandId, label: &str, style: Style) {
        let cols = width(label);
        if cols > area.width || cols == 0 || area.is_empty() {
            return;
        }
        let area = top(left_of(area, cols), 1);
        self.background(area, style);
        self.label(area, label, style);
        self.chip_hit(area, action, Mark::Chip);
    }

    pub fn button(&mut self, area: Rect, button: &Button<'_>) -> u16 {
        let cols = button.width().min(area.width);
        if cols < 3 || area.is_empty() {
            return 0;
        }
        let area = top(left_of(area, cols), 1);
        let style = match button.kind {
            ButtonKind::Regular if self.styles.flat => self.styles.surface.patch(BOLD),
            ButtonKind::Regular => self.styles.surface,
            ButtonKind::Primary => self.styles.primary,
        };
        self.background(area, style);
        let inner = inset_x(area, 1);
        self.label(inner, &button.label, style);
        if let Some(key) = &button.key {
            let key_style = match button.kind {
                ButtonKind::Primary => style.remove_modifier(Modifier::BOLD),
                ButtonKind::Regular => style.patch(Style {
                    fg: self.styles.muted.fg,
                    ..Style::new()
                }),
            };
            let offset = width(&button.label).saturating_add(1);
            if offset < inner.width {
                self.label(after(inner, offset), key, key_style);
            }
        }
        let mark = if self.styles.monochrome {
            self.label(left_of(area, 1), "[", style);
            self.label(right_of(area, 1), "]", style);
            Mark::Brackets
        } else {
            Mark::Chip
        };
        self.chip_hit(area, button.action, mark);
        cols
    }

    fn chip_hit(&mut self, area: Rect, action: CommandId, mark: Mark) {
        let focus = Focus::Button(action);
        self.map.control(area, focus);
        self.marks.push((focus, area, mark));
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

pub(in crate::tui) fn button_rows(cols: u16, buttons: &[Button<'_>]) -> u16 {
    button_positions(cols, buttons)
        .last()
        .map_or(0, |(_, _, row)| row + 1)
}

pub(in crate::tui) fn button_columns(buttons: &[Button<'_>]) -> u16 {
    buttons
        .iter()
        .map(|button| button.width().saturating_add(1))
        .fold(0, u16::saturating_add)
        .saturating_sub(1)
}
