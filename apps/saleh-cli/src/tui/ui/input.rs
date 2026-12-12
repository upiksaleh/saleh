use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::tui::commands::CommandId;
use crate::tui::hit::Focus;
use crate::tui::theme::BOLD;

use super::{
    Mark, Ui,
    layout::{after, inset_x, right_of},
    text_view::{shorten, width},
};

pub(in crate::tui) fn edit_input(text: &mut String, code: KeyCode) -> bool {
    match code {
        KeyCode::Backspace => {
            if let Some((index, _)) = text.grapheme_indices(true).next_back() {
                text.truncate(index);
            }
        }
        KeyCode::Char(ch) if !ch.is_control() => text.push(ch),
        _ => return false,
    }
    true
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

impl Ui<'_, '_, '_> {
    pub fn input(&mut self, area: Rect, text: &str, placeholder: &str) {
        if area.width < 3 || area.is_empty() {
            return;
        }
        self.background(area, self.styles.surface);
        let content = if text.is_empty() {
            shorten(placeholder, area.width - 2).into_owned()
        } else {
            input_tail(text, area.width - 2)
        };
        let (open, close) = self.edges();
        let left = format!("{open}{content}");
        self.label(
            area,
            &left,
            if text.is_empty() {
                self.styles.muted
            } else {
                self.styles.surface
            },
        );
        self.label(right_of(area, 1), close, self.styles.surface);
        self.map.control(area, Focus::Input);
        self.marks.push((Focus::Input, area, Mark::Brackets));
    }
}

impl Ui<'_, '_, '_> {
    /// A full-width search row: "/ " and the placeholder until `query` holds the typed text.
    /// While idle the row is a button for `action`; while typing it is the focused input and
    /// `count` sits at the right edge.
    pub fn search_field(
        &mut self,
        area: Rect,
        action: CommandId,
        query: Option<&str>,
        placeholder: &str,
        count: Option<&str>,
    ) {
        if area.width < 4 || area.is_empty() {
            return;
        }
        let area = super::layout::top(area, 1);
        let fill = if self.styles.flat {
            self.styles.base
        } else {
            self.styles.raised
        };
        self.background(area, fill);
        self.label(
            inset_x(area, 1),
            "/",
            fill.patch(self.styles.accent).patch(BOLD),
        );
        let count = count.filter(|_| area.width >= 40 && query.is_some());
        let reserved = count.map_or(0, |count| width(count) + 2);
        let text = after(area, 3);
        let text = Rect {
            width: text.width.saturating_sub(reserved + 1),
            ..text
        };
        match query {
            Some(query) => {
                self.label(text, &input_tail(query, text.width), fill);
                if let Some(count) = count {
                    self.label(
                        right_of(inset_x(area, 1), width(count)),
                        count,
                        fill.patch(self.styles.muted),
                    );
                }
                self.map.control(area, Focus::Input);
            }
            None => {
                self.label(text, placeholder, fill.patch(self.styles.faint));
                let focus = Focus::Button(action);
                self.map.control(area, focus);
                self.marks.push((focus, area, Mark::Brackets));
            }
        }
    }
}
