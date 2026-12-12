use std::borrow::Cow;

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};

use crate::tui::commands::Action;
use crate::tui::hit::Focus;
use crate::tui::theme::tokens::{PRIMARY, SELECTED, SURFACE};

use super::{
    Mark, Ui,
    layout::{left_of, top},
    text_view::{shorten, width},
};

pub(in crate::tui) struct Button<'a> {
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

impl Ui<'_, '_, '_> {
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
