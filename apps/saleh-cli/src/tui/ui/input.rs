use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::tui::hit::Focus;

use super::{Mark, Ui, layout::right_of, text_view::shorten};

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
