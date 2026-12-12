use std::borrow::Cow;
use std::ops::Range;

use arabic_reshaper::ArabicReshaper;
use crossterm::event::KeyCode;
use ratatui::{layout::Rect, style::Style, text::Line, widgets::Paragraph};
use unicode_bidi::{BidiInfo, Level, ParagraphBidiInfo};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::tui::hit::Focus;

use super::{Ui, layout::left_of};

pub(in crate::tui) struct VerseLayout {
    reshaper: Option<ArabicReshaper<'static>>,
}

impl VerseLayout {
    pub(in crate::tui) fn new(terminal_bidi: bool) -> Self {
        let reshaper = (!terminal_bidi).then(|| {
            let mut reshaper = ArabicReshaper::new();
            reshaper.configuration.insert("delete_harakat", false);
            reshaper.configuration.insert("support_ligatures", false);
            reshaper
        });
        Self { reshaper }
    }

    pub(in crate::tui) fn lines(&self, text: &str, width: u16, arabic: bool) -> Vec<Line<'static>> {
        self.anchored_lines(text, width, arabic)
            .into_iter()
            .map(|(_, line)| line)
            .collect()
    }

    pub(in crate::tui) fn anchored_lines(
        &self,
        text: &str,
        width: u16,
        arabic: bool,
    ) -> Vec<(usize, Line<'static>)> {
        let mut lines = Vec::new();
        let mut offset = 0;
        for paragraph in text.split(['\n', '\u{2028}', '\u{2029}']) {
            let shaped = match &self.reshaper {
                Some(reshaper) => shape_paragraph(paragraph, reshaper),
                None => Cow::Borrowed(paragraph),
            };
            let bidi = ParagraphBidiInfo::new(&shaped, arabic.then(Level::rtl));
            for range in wrap(&shaped, width) {
                let start = offset + range.start;
                let line = if self.reshaper.is_some() && !bidi.is_pure_ltr {
                    visual_line(&bidi, range)
                } else {
                    shaped[range].to_owned()
                };
                let line = if bidi.paragraph_level.is_rtl() {
                    Line::from(line).right_aligned()
                } else {
                    Line::from(line)
                };
                lines.push((start, line));
            }
            offset += shaped.len() + 1;
        }
        lines
    }
}

fn shape_paragraph<'a>(paragraph: &'a str, reshaper: &ArabicReshaper<'_>) -> Cow<'a, str> {
    if !paragraph
        .chars()
        .any(|ch| unicode_bidi::bidi_class(ch) == unicode_bidi::BidiClass::AL)
    {
        return Cow::Borrowed(paragraph);
    }

    // Joining does not cross spaces. Shape words separately before wrapping.
    let shaped = paragraph
        .split_word_bounds()
        .map(|word| {
            if word.chars().nth(4096).is_none() {
                Cow::Owned(reshaper.reshape(word))
            } else {
                Cow::Borrowed(word)
            }
        })
        .collect();
    Cow::Owned(shaped)
}

fn visual_line(bidi: &ParagraphBidiInfo<'_>, range: Range<usize>) -> String {
    let levels = bidi.reordered_levels(range.clone());
    let clusters: Vec<_> = bidi.text[range.clone()]
        .grapheme_indices(true)
        .map(|(offset, cluster)| (levels[range.start + offset], cluster))
        .collect();
    // Reorder clusters instead of individual codepoints so each mark follows its base.
    let cluster_levels: Vec<_> = clusters.iter().map(|(level, _)| *level).collect();
    let mut line = String::new();
    for index in BidiInfo::reorder_visual(&cluster_levels) {
        let (level, cluster) = clusters[index];
        if level.is_rtl() {
            line.extend(
                cluster
                    .chars()
                    .map(|ch| unicode_bidi_mirroring::get_mirrored(ch).unwrap_or(ch)),
            );
        } else {
            line.push_str(cluster);
        }
    }
    line
}

fn wrap(text: &str, width: u16) -> Vec<Range<usize>> {
    let clusters: Vec<_> = text.grapheme_indices(true).collect();
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    let mut start = 0;
    while start < clusters.len() {
        let mut cols = 0;
        let mut end = start;
        let mut last_break = None;
        while let Some((_, cluster)) = clusters.get(end) {
            let whitespace = cluster.chars().all(char::is_whitespace);
            if whitespace && end > start {
                last_break = Some(end);
            }
            let cols_after = cols + cluster.width();
            if end > start && cols_after > width {
                break;
            }
            cols = cols_after;
            end += 1;
        }
        if end < clusters.len() {
            end = last_break.unwrap_or(end);
        }
        let from = clusters[start].0;
        let to = clusters.get(end).map_or(text.len(), |cluster| cluster.0);
        lines.push(from..(from + text[from..to].trim_end().len()));
        start = end;
        while clusters
            .get(start)
            .is_some_and(|(_, cluster)| cluster.chars().all(char::is_whitespace))
        {
            start += 1;
        }
    }
    if lines.is_empty() {
        lines.push(0..0);
    }
    lines
}

pub(in crate::tui) type TextAnchor = (usize, usize);

#[derive(Default)]
pub(in crate::tui) struct Scroll {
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

pub(in crate::tui) fn width(text: &str) -> u16 {
    text.width().try_into().unwrap_or(u16::MAX)
}

pub(in crate::tui) fn widest_line(text: &str) -> u16 {
    text.split(['\n', '\u{2028}', '\u{2029}'])
        .map(width)
        .max()
        .unwrap_or_default()
}

pub(in crate::tui) fn shorten(text: &str, available: u16) -> Cow<'_, str> {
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

impl Ui<'_, '_, '_> {
    pub fn paragraph(&mut self, area: Rect, text: &str, style: Style) {
        let lines = self.layout.lines(text, area.width, false);
        self.frame
            .render_widget(Paragraph::new(lines).style(style), area);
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
}
