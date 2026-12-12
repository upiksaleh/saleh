use std::borrow::Cow;
use std::fmt::Write as _;

use crossterm::event::KeyCode;
use saleh_reader::{EditionKind, Reader, SurahId, Verse};
use unicode_segmentation::UnicodeSegmentation;

use crate::bookmarks::{Bookmarks, OpenedEdition};
use crate::editions::{Installation, Library};
use crate::profile::StoreResult;

use super::interaction::{Focus, ListCursor, Scroll};
use super::listen::Choices;
use super::messages::Messages;
use super::surahs;

pub(super) struct Home {
    pub editions: Vec<Installation>,
    pub cursor: ListCursor,
    surahs: Vec<SurahId>,
    search: Option<Search>,
}

struct Search {
    query: String,
    original: ListCursor,
    focus: Option<Focus>,
}

impl Home {
    pub fn load(library: &Library) -> StoreResult<Self> {
        let editions = library.installations(true)?;
        let surahs = Self::coverage(&editions);
        let cursor = ListCursor::new((!surahs.is_empty()).then_some(0));
        Ok(Self {
            editions,
            cursor,
            surahs,
            search: None,
        })
    }

    pub fn refresh(&mut self, library: &Library) -> StoreResult<()> {
        let editions = library.installations(true)?;
        let coverage = Self::coverage(&editions);
        if self.surahs != coverage {
            let previous = self.selected();
            self.search = None;
            self.surahs = coverage;
            self.reselect(previous);
        }
        self.editions = editions;
        Ok(())
    }

    fn coverage(editions: &[Installation]) -> Vec<SurahId> {
        editions
            .iter()
            .find(|edition| edition.kind == EditionKind::ArabicText && edition.has_files())
            .into_iter()
            .flat_map(|arabic| arabic.first_surah..=arabic.last_surah)
            .filter_map(|number| SurahId::try_from(u16::from(number)).ok())
            .collect()
    }

    pub fn has_surahs(&self) -> bool {
        !self.surahs.is_empty()
    }

    pub fn query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    pub fn visible_surahs(&self) -> impl Iterator<Item = SurahId> + '_ {
        let query = search_key(self.query().unwrap_or_default());
        let number = query.parse::<u8>().ok();
        self.surahs.iter().copied().filter(move |surah| {
            number.map_or_else(
                || query.is_empty() || search_key(surahs::name(*surah)).contains(&query),
                |number| surah.number() == number,
            )
        })
    }

    pub fn selected(&self) -> Option<SurahId> {
        self.visible_surahs().nth(self.cursor.selected()?)
    }

    pub fn select(&mut self, id: SurahId) -> bool {
        let index = self.visible_surahs().position(|surah| surah == id);
        if index.is_some() {
            self.cursor.select(index);
        }
        index.is_some()
    }

    fn reselect(&mut self, previous: Option<SurahId>) {
        let index = self
            .visible_surahs()
            .position(|id| Some(id) == previous)
            .or_else(|| self.visible_surahs().next().map(|_| 0));
        self.cursor.select(index);
    }

    pub fn start_search(&mut self, focus: Option<Focus>) {
        if self.search.is_none() {
            self.search = Some(Search {
                query: String::new(),
                original: self.cursor.clone(),
                focus,
            });
        }
    }

    pub fn edit_search(&mut self, key: KeyCode) {
        let previous = self.selected();
        if let Some(search) = &mut self.search {
            if edit_input(&mut search.query, key) {
                self.reselect(previous);
            } else {
                self.navigate(key);
            }
        }
    }

    pub fn cancel_search(&mut self) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        search.focus
    }

    pub fn finish_search(&mut self, surah: SurahId) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        self.reselect(Some(surah));
        search.focus
    }

    pub fn navigate(&mut self, key: KeyCode) {
        let count = self.visible_surahs().count();
        self.cursor.navigate(count, key);
    }

    pub fn scroll(&mut self, delta: isize) {
        let count = self.visible_surahs().count();
        self.cursor.scroll(count, delta);
    }
}

fn search_key(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

pub(super) struct Editions {
    // An empty choice clears the active translation.
    pub choices: Choices<Option<Installation>>,
    pub translations_only: bool,
}

impl Editions {
    pub fn load(library: &Library, translations_only: bool) -> StoreResult<Self> {
        let (arabic, translations): (Vec<_>, Vec<_>) = library
            .installations(false)?
            .into_iter()
            .partition(|edition| edition.kind == EditionKind::ArabicText);
        let mut choices = Vec::new();
        if !translations_only {
            choices.extend(arabic.into_iter().map(Some));
        }
        if !translations.is_empty() {
            choices.push(None);
            choices.extend(translations.into_iter().map(Some));
        }
        let selected = choices
            .iter()
            .position(|choice| choice.as_ref().is_some_and(|edition| edition.active));
        Ok(Self {
            choices: Choices::new(choices, selected),
            translations_only,
        })
    }
}

pub(super) struct Reading {
    pub arabic: OpenedEdition,
    pub translation: Option<OpenedEdition>,
    pub translation_error: Option<String>,
    pub surah: SurahId,
    pub ayah: u16,
    pub bookmark: Option<String>,
    pub ayahs: ListCursor,
    pub scroll: Scroll,
}

impl Reading {
    pub fn open(library: &Library, surah: SurahId) -> StoreResult<Self> {
        let (arabic, translation) = library.active_sources(true)?;
        let arabic = OpenedEdition::open(arabic, EditionKind::ArabicText)?;
        arabic.reader.surah(surah)?;
        let translation = translation
            .map(|source| OpenedEdition::open(source, EditionKind::Translation))
            .transpose();
        let (translation, translation_error) = match translation {
            Ok(edition) => (edition, None),
            Err(error) => (None, Some(error.to_string())),
        };
        Ok(Self {
            arabic,
            translation,
            translation_error,
            surah,
            ayah: 1,
            bookmark: None,
            ayahs: ListCursor::new(Some(0)),
            scroll: Scroll::default(),
        })
    }

    pub fn open_bookmark(bookmarks: &Bookmarks, name: &str) -> StoreResult<Self> {
        let opened = bookmarks.open(name)?;
        Ok(Self {
            arabic: opened.arabic,
            translation: opened.translation,
            translation_error: None,
            surah: opened.reference.surah(),
            ayah: opened.reference.ayah(),
            bookmark: Some(name.to_owned()),
            ayahs: ListCursor::new(None),
            scroll: Scroll::default(),
        })
    }

    pub fn total(&self) -> u16 {
        self.arabic
            .reader
            .edition()
            .numbering
            .verse_count(self.surah)
    }

    pub fn verse(&self) -> &Verse {
        let verses = self
            .arabic
            .reader
            .surah(self.surah)
            .expect("the reader contains the open surah")
            .verses();
        &verses[usize::from(self.ayah - 1)]
    }

    pub fn translated(&self) -> Option<(&OpenedEdition, &Verse)> {
        let edition = self.translation.as_ref()?;
        let verse = edition.reader.verse(self.verse().reference()).ok()?;
        Some((edition, verse))
    }

    pub fn move_ayah(&mut self, key: KeyCode) {
        let ayah = match key {
            KeyCode::Up | KeyCode::Left => self.ayah.saturating_sub(1).max(1),
            KeyCode::Down | KeyCode::Right => (self.ayah + 1).min(self.total()),
            KeyCode::Home => 1,
            KeyCode::End => self.total(),
            _ => return,
        };
        self.set_ayah(ayah);
    }

    pub fn set_ayah(&mut self, ayah: u16) {
        if self.bookmark.is_none() && (1..=self.total()).contains(&ayah) {
            self.ayahs.select(Some(usize::from(ayah - 1)));
            if self.ayah != ayah {
                self.ayah = ayah;
                self.scroll = Scroll::default();
            }
        }
    }
}

pub(super) fn edit_input(text: &mut String, code: KeyCode) -> bool {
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

pub(super) fn kind_name(messages: &Messages, kind: EditionKind) -> Cow<'_, str> {
    messages.text(match kind {
        EditionKind::ArabicText => "arabic",
        EditionKind::Translation => "translation",
    })
}

pub(super) fn short_citation(messages: &Messages, id: &str, rev: &str) -> String {
    messages
        .format("short-citation", &[("edition", id), ("revision", rev)])
        .into_owned()
}

pub(super) fn edition_details(messages: &Messages, edition: &Installation) -> String {
    let coverage = messages.format(
        "edition-coverage",
        &[
            ("first", &edition.first_surah.to_string()),
            ("last", &edition.last_surah.to_string()),
        ],
    );
    let mut details = format!(
        "#{} · {} ({})\n{coverage}\n{}\n",
        edition.installation_id,
        kind_name(messages, edition.kind),
        edition.language,
        edition.directory.display(),
    );
    match edition.open() {
        Ok(reader) => details.push_str(&reader_details(messages, &reader)),
        Err(error) => {
            let _ = write!(details, "{}\n{error}", messages.text("reinstall"));
        }
    }
    details
}

fn reader_details(messages: &Messages, reader: &Reader) -> String {
    let edition = reader.edition();
    let citation = messages.format(
        "edition-citation",
        &[
            ("provider", &edition.provider),
            ("edition", &edition.id),
            ("revision", &edition.revision),
        ],
    );
    let attribution = &edition.attribution;
    let mut details = format!("{} · {citation}\n", kind_name(messages, reader.kind()));
    if let Some(translator) = reader.translator() {
        let _ = writeln!(
            details,
            "{}",
            messages.format("translator", &[("name", translator)])
        );
    }
    let _ = write!(
        details,
        "{}\n{}\n{}\n{}",
        attribution.publisher, attribution.source_url, attribution.license_url, attribution.notice
    );
    details
}

pub(super) fn source_details(messages: &Messages, reading: &Reading) -> String {
    let mut details = reader_details(messages, &reading.arabic.reader);
    if let Some(translation) = &reading.translation {
        let _ = write!(
            details,
            "\n\n{}",
            reader_details(messages, &translation.reader)
        );
    }
    details
}
