//! Localized display text that is safe to render in a terminal.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Longest title kept after cleaning, in characters.
pub const MAX_TITLE_CHARS: usize = 200;
/// Longest description or note kept after cleaning, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 2000;

/// Remove characters that can change terminal state or reorder text.
///
/// C0 and C1 controls, DEL and the bidirectional embedding, override and isolate
/// characters are dropped. Line breaks and tabs become spaces.
pub fn clean(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => None,
            c => Some(c),
        })
        .collect()
}

pub(crate) fn has_unsafe_chars(value: &str) -> bool {
    clean(value) != value
}

/// Shorten text to `max` characters, ending with an ellipsis when cut.
pub fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Text keyed by BCP 47 language tag, such as `{"id": "Juz Amma", "en": "Juz Amma"}`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Text(BTreeMap<String, String>);

impl Text {
    pub fn new(language: &str, value: &str) -> Self {
        Self(BTreeMap::from([(language.to_owned(), value.to_owned())]))
    }

    /// Text in `language`, then English, then the first language present.
    pub fn get(&self, language: &str) -> &str {
        self.0
            .get(language)
            .or_else(|| self.0.get("en"))
            .or_else(|| self.0.values().next())
            .map_or("", String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.0.values().all(|value| value.trim().is_empty())
    }

    pub fn languages(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub(crate) fn limit(&mut self, max: usize) {
        for value in self.0.values_mut() {
            *value = truncate(value.trim(), max);
        }
    }
}

pub(crate) fn language_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 35
        && tag.split('-').all(|part| {
            !part.is_empty() && part.len() <= 8 && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_terminal_escapes_and_bidi_overrides() {
        let hostile = "Al\u{1b}[2J-Fatiha\u{7}\u{202E}lmth\u{2066}\u{9b}31m\u{7f}";
        assert_eq!(clean(hostile), "Al[2J-Fatihalmth31m");
    }

    #[test]
    fn turns_line_breaks_into_spaces() {
        assert_eq!(clean("Juz\nAmma\tsiang"), "Juz Amma siang");
    }

    #[test]
    fn keeps_arabic_text() {
        assert_eq!(clean("محمود خليل الحصري"), "محمود خليل الحصري");
    }

    #[test]
    fn picks_requested_language_then_english() {
        let mut text = Text::new("id", "Tilawah");
        text.0.insert("en".into(), "Recitation".into());
        assert_eq!(text.get("id"), "Tilawah");
        assert_eq!(text.get("ar"), "Recitation");
        assert_eq!(Text::new("ar", "تلاوة").get("id"), "تلاوة");
    }

    #[test]
    fn truncates_long_titles_with_an_ellipsis() {
        let mut text = Text::new("en", &"a".repeat(300));
        text.limit(MAX_TITLE_CHARS);
        assert_eq!(text.get("en").chars().count(), MAX_TITLE_CHARS);
        assert!(text.get("en").ends_with('…'));
    }
}
