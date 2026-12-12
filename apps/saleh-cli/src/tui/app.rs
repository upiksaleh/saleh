use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;
use saleh_reader::{EditionKind, SurahId, Verse};
use unicode_segmentation::UnicodeSegmentation;

use crate::bookmarks::{Bookmark, Bookmarks, OpenedEdition};
use crate::editions::{EditionSource, Installation, Library};
use crate::profile::StoreResult;

use super::listen::{self, Action, Browser, Screen};
use super::messages::{Language, Messages};
use super::render::{edition_details, source_details};
use crate::playback::Playback;

pub(super) enum Effect {
    None,
    Copy(String),
    Quit,
}

pub(super) struct App {
    profile: PathBuf,
    language: Language,
    offline: bool,
    playback: Option<Box<Playback>>,
    library: Library,
    bookmarks: Bookmarks,
    pages: Vec<Page>,
    messages: Messages,
    notice: Option<String>,
}

pub(super) enum Page {
    Home(Home),
    Listen(Browser),
    Editions(Editions),
    Bookmarks(BookmarkList),
    Reading(Box<Reading>),
    Text(TextPage),
}

pub(super) type Shortcut = (&'static str, &'static str);

impl Page {
    pub(super) fn shortcuts(&self) -> (&'static [Shortcut], &'static [Shortcut]) {
        match self {
            Self::Home(home) if home.search.is_some() => (
                &[
                    ("Esc", "action-cancel"),
                    ("Enter", "action-open"),
                    ("↑↓", "action-move"),
                ],
                &[],
            ),
            Self::Home(home) if !home.has_surahs() => (
                &[
                    ("r", "action-refresh"),
                    ("l", "recordings"),
                    ("e", "editions"),
                    ("b", "bookmarks"),
                    ("q", "action-quit"),
                ],
                &[],
            ),
            Self::Home(_) => (
                &[
                    ("↑↓", "action-move"),
                    ("Enter", "action-open"),
                    ("l", "recordings"),
                    ("e", "editions"),
                    ("b", "bookmarks"),
                    ("q", "action-quit"),
                ],
                &[("/", "action-search"), ("r", "action-refresh")],
            ),
            Self::Editions(_) => (
                &[
                    ("Enter", "action-select"),
                    ("Esc", "action-back"),
                    ("↑↓", "action-move"),
                    ("i", "action-details"),
                ],
                &[],
            ),
            Self::Bookmarks(_) => (
                &[
                    ("Enter", "action-open"),
                    ("Esc", "action-back"),
                    ("↑↓", "action-move"),
                ],
                &[],
            ),
            Self::Reading(reading) => match &reading.input {
                Some(ReadingInput::Bookmark(_)) => {
                    (&[("Enter", "action-save"), ("Esc", "action-cancel")], &[])
                }
                Some(ReadingInput::Jump(_)) => {
                    (&[("Enter", "action-jump"), ("Esc", "action-cancel")], &[])
                }
                None if reading.bookmark.is_some() => (
                    &[
                        ("Esc", "action-back"),
                        ("a", "sources"),
                        ("l", "recordings"),
                        ("m", "action-bookmark"),
                    ],
                    &[("y", "action-copy"), ("PgUp/PgDn", "action-scroll")],
                ),
                None => (
                    &[
                        ("↑↓", "action-ayah"),
                        ("g", "action-jump"),
                        ("t", "translation"),
                        ("Esc", "action-back"),
                        ("m", "action-bookmark"),
                        ("a", "sources"),
                        ("l", "recordings"),
                    ],
                    &[("y", "action-copy"), ("PgUp/PgDn", "action-scroll")],
                ),
            },
            Self::Listen(browser) if browser.busy() => (&[("q", "action-quit")], &[]),
            Self::Listen(browser) => match browser.screen() {
                Screen::Installed(_) if browser.offline => (
                    &[
                        ("Enter", "action-play"),
                        ("0", "action-from-start"),
                        ("Esc", "action-back"),
                    ],
                    &[("↑↓", "action-move")],
                ),
                Screen::Installed(_) => (
                    &[
                        ("/", "catalog-search"),
                        ("Enter", "action-play"),
                        ("0", "action-from-start"),
                        ("Esc", "action-back"),
                    ],
                    &[("↑↓", "action-move")],
                ),
                Screen::Search(_) => (&[("Enter", "action-find"), ("Esc", "action-back")], &[]),
                Screen::Reciters(_) | Screen::Sets(_) => (
                    &[
                        ("Enter", "action-select"),
                        ("Esc", "action-back"),
                        ("↑↓", "action-move"),
                    ],
                    &[],
                ),
                Screen::Surahs { .. } => (
                    &[
                        ("Enter", "action-stream"),
                        ("d", "action-download"),
                        ("Esc", "action-back"),
                    ],
                    &[("0", "action-from-start"), ("↑↓", "action-move")],
                ),
            },
            Self::Text(_) => (&[("Esc", "action-back"), ("↑↓", "action-scroll")], &[]),
        }
    }

    pub(super) fn editing(&self) -> bool {
        match self {
            Self::Home(home) => home.search.is_some(),
            Self::Reading(reading) => reading.input.is_some(),
            Self::Listen(browser) => browser.editing(),
            _ => false,
        }
    }

    pub(super) fn accepts_help(&self) -> bool {
        !self.editing()
            && !matches!(self, Self::Text(text) if text.title == "help")
            && !matches!(self, Self::Listen(browser) if browser.busy())
    }
}

pub(super) struct Home {
    pub editions: Vec<Installation>,
    surahs: Vec<SurahId>,
    search: Option<SurahSearch>,
    pub cursor: ListState,
}

struct SurahSearch {
    query: String,
    original: SurahId,
}

impl Home {
    fn load(library: &Library, previous: Option<SurahId>) -> StoreResult<Self> {
        let editions = library.installations(true)?;
        let surahs: Vec<_> = editions
            .iter()
            .find(|edition| edition.kind == EditionKind::ArabicText && edition.has_files())
            .into_iter()
            .flat_map(|arabic| arabic.first_surah..=arabic.last_surah)
            .filter_map(|number| SurahId::try_from(u16::from(number)).ok())
            .collect();
        let selected = surahs.iter().position(|id| Some(*id) == previous);
        let cursor = ListState::default().with_selected(selected.or(first_index(&surahs)));
        Ok(Self {
            editions,
            surahs,
            search: None,
            cursor,
        })
    }

    pub(super) fn has_surahs(&self) -> bool {
        !self.surahs.is_empty()
    }

    pub(super) fn query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    pub(super) fn visible_surahs(&self) -> impl Iterator<Item = SurahId> + '_ {
        let query = search_key(self.query().unwrap_or_default());
        let number = query.parse::<u8>().ok();
        self.surahs.iter().copied().filter(move |surah| {
            number.map_or_else(
                || query.is_empty() || search_key(super::surahs::name(*surah)).contains(&query),
                |number| surah.number() == number,
            )
        })
    }

    fn selected(&self) -> Option<SurahId> {
        self.visible_surahs().nth(self.cursor.selected()?)
    }

    fn reselect(&mut self, previous: Option<SurahId>) {
        let selected = self
            .visible_surahs()
            .position(|id| Some(id) == previous)
            .or_else(|| self.visible_surahs().next().map(|_| 0));
        self.cursor.select(selected);
    }

    fn on_search(&mut self, code: KeyCode) {
        let previous = self.selected();
        let search = self.search.as_mut().expect("surah search is open");
        match code {
            KeyCode::Esc => {
                let original = search.original;
                self.close_search(original);
            }
            code if edit_input(&mut search.query, code) => self.reselect(previous),
            code => self.move_cursor(code),
        }
    }

    fn close_search(&mut self, selected: SurahId) {
        self.search = None;
        self.reselect(Some(selected));
    }

    fn move_cursor(&mut self, code: KeyCode) {
        let count = self.visible_surahs().count();
        move_cursor(&mut self.cursor, count, code);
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
    pub choices: Vec<Option<Installation>>,
    pub cursor: ListState,
    pub translations_only: bool,
}

impl Editions {
    fn load(library: &Library, translations_only: bool) -> StoreResult<Self> {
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
        let cursor = ListState::default().with_selected(selected.or(first_index(&choices)));
        Ok(Self {
            choices,
            cursor,
            translations_only,
        })
    }
}

pub(super) struct BookmarkList {
    pub items: Vec<(String, Bookmark)>,
    pub cursor: ListState,
}

pub(super) struct Reading {
    pub arabic: OpenedEdition,
    pub translation: Option<OpenedEdition>,
    pub translation_error: Option<String>,
    pub surah: SurahId,
    pub ayah: u16,
    pub bookmark: Option<String>,
    pub input: Option<ReadingInput>,
    pub scroll: Scroll,
}

pub(super) enum ReadingInput {
    Bookmark(String),
    Jump(String),
}

impl Reading {
    pub(super) fn total(&self) -> u16 {
        self.arabic
            .reader
            .edition()
            .numbering
            .verse_count(self.surah)
    }

    pub(super) fn verse(&self) -> &Verse {
        let verses = self
            .arabic
            .reader
            .surah(self.surah)
            .expect("the reader contains the open surah")
            .verses();
        &verses[usize::from(self.ayah - 1)]
    }

    pub(super) fn translated(&self) -> Option<(&OpenedEdition, &Verse)> {
        let edition = self.translation.as_ref()?;
        let verse = edition.reader.verse(self.verse().reference()).ok()?;
        Some((edition, verse))
    }

    fn move_ayah(&mut self, key: KeyCode) {
        let ayah = match key {
            KeyCode::Up | KeyCode::Left => self.ayah.saturating_sub(1).max(1),
            KeyCode::Down | KeyCode::Right => (self.ayah + 1).min(self.total()),
            KeyCode::Home => 1,
            KeyCode::End => self.total(),
            _ => return,
        };
        self.set_ayah(ayah);
    }

    fn set_ayah(&mut self, ayah: u16) {
        if self.ayah != ayah {
            self.ayah = ayah;
            self.scroll.offset = 0;
        }
    }
}

pub(super) struct TextPage {
    pub title: &'static str,
    pub body: String,
    pub scroll: Scroll,
}

fn text_page(title: &'static str, body: String) -> Page {
    Page::Text(TextPage {
        title,
        body,
        scroll: Scroll::default(),
    })
}

#[derive(Default)]
pub(super) struct Scroll {
    pub offset: usize,
    pub height: usize,
}

impl Scroll {
    fn move_page(&mut self, key: KeyCode) {
        self.offset = match key {
            KeyCode::PageUp => self.offset.saturating_sub(self.height.max(1)),
            KeyCode::PageDown => self.offset.saturating_add(self.height.max(1)),
            _ => self.offset,
        };
    }

    fn move_in_text(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => self.offset = self.offset.saturating_sub(1),
            KeyCode::Down => self.offset = self.offset.saturating_add(1),
            KeyCode::Home => self.offset = 0,
            KeyCode::End => self.offset = usize::MAX,
            _ => self.move_page(key),
        }
    }
}

impl App {
    pub(super) fn new(profile: PathBuf, language: Language, offline: bool) -> StoreResult<Self> {
        let bookmarks = Bookmarks::new(&profile);
        let library = Library::new(profile.clone());
        let home = Home::load(&library, None)?;
        Ok(Self {
            library,
            bookmarks,
            messages: Messages::new(language),
            profile,
            language,
            offline,
            playback: None,
            pages: vec![Page::Home(home)],
            notice: None,
        })
    }

    pub(super) fn view(&mut self) -> (&mut Page, &Messages, Option<&str>) {
        (
            self.pages.last_mut().expect("the library page stays open"),
            &self.messages,
            self.notice.as_deref(),
        )
    }

    pub(super) fn on_key(&mut self, key: KeyEvent) -> Effect {
        self.notice = None;
        match self.apply_key(key) {
            Ok(effect) => effect,
            Err(error) => {
                self.pages.push(text_page("error", error.to_string()));
                Effect::None
            }
        }
    }

    pub fn ticking(&self) -> bool {
        self.playback.is_some() || matches!(self.pages.last(), Some(Page::Listen(b)) if b.busy())
    }

    pub fn stop(&mut self) -> StoreResult<()> {
        listen::stop(&mut self.playback)
    }

    pub fn tick(&mut self) {
        if let Some(player) = &mut self.playback {
            match player.poll() {
                Ok(true) => {
                    self.playback = None;
                    self.notice = Some(self.messages.text("audio-finished").into_owned());
                }
                Ok(false) => (),
                Err(error) => {
                    self.playback = None;
                    self.notice = Some(error.to_string());
                }
            }
        }
        if let Some(Page::Listen(browser)) = self.pages.last_mut() {
            match browser.poll(&self.messages) {
                Ok(action) => self.listen_action(action),
                Err(error) => self.pages.push(text_page("error", error.to_string())),
            }
        }
    }

    fn listen_action(&mut self, action: Action) {
        match action {
            Action::Stay => (),
            Action::Close => {
                self.pages.pop();
            }
            Action::Playing(player) => {
                self.pages.pop();
                if !player.resumable {
                    self.notice = Some(self.messages.text("audio-no-revision").into_owned());
                }
                self.playback = Some(player);
            }
        }
    }

    pub(super) fn offline(&self) -> bool {
        self.offline
    }

    pub fn player_status(&self) -> Option<(String, &str, &str)> {
        let p = self.playback.as_ref()?;
        let state = self.messages.text(if p.paused {
            "audio-paused"
        } else {
            "audio-playing"
        });
        let source = self.messages.text(if p.streaming {
            "audio-stream"
        } else {
            "audio-local"
        });
        let seconds = p.position.as_secs();
        let status = format!("{state} {}:{:02} · {source}", seconds / 60, seconds % 60);
        Some((status, &p.reciter, &p.source))
    }

    fn apply_key(&mut self, key: KeyEvent) -> StoreResult<Effect> {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(Effect::Quit);
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return Ok(Effect::None);
        }
        match self.pages.last_mut() {
            Some(Page::Home(home)) if home.search.is_some() => {
                if key.code == KeyCode::Enter {
                    if let Some(surah) = home.selected() {
                        let page = open_surah(&self.library, surah)?;
                        home.close_search(surah);
                        self.pages.push(page);
                    }
                } else {
                    home.on_search(key.code);
                }
                return Ok(Effect::None);
            }
            Some(Page::Reading(reading)) if reading.input.is_some() => {
                self.notice = edit_reading(reading, &self.bookmarks, &self.messages, key.code)?;
                return Ok(Effect::None);
            }
            _ => (),
        }
        let typing_query = matches!(self.pages.last(), Some(Page::Listen(b)) if b.editing());
        if !typing_query {
            match key.code {
                KeyCode::Char('q') => return Ok(Effect::Quit),
                KeyCode::Char(' ') => {
                    if let Some(player) = &mut self.playback {
                        player.pause(!player.paused)?;
                    }
                    return Ok(Effect::None);
                }
                _ => (),
            }
        }
        let page = self.pages.last().expect("the library page stays open");
        if key.code == KeyCode::Char('?') && page.accepts_help() {
            let (primary, more) = page.shortcuts();
            let mut help: Vec<_> = primary
                .iter()
                .chain(more)
                .map(|(key, label)| format!("{key}  {}", self.messages.text(label)))
                .collect();
            if self.playback.is_some() {
                help.push(self.messages.text("keys-player").into_owned());
                if matches!(page, Page::Home(_) | Page::Reading(_)) {
                    help.push(format!("i  {}", self.messages.text("audio-source")));
                }
            }
            self.pages.push(text_page("help", help.join("\n")));
            return Ok(Effect::None);
        }
        if let Some(Page::Listen(browser)) = self.pages.last_mut() {
            let action = browser.key(key.code, &self.messages, &mut self.playback)?;
            self.listen_action(action);
            return Ok(Effect::None);
        }
        if matches!(self.pages.last(), Some(Page::Reading(_) | Page::Home(_))) {
            if key.code == KeyCode::Char('l') {
                let preferred = match self.pages.last() {
                    Some(Page::Reading(reading)) => Some(reading.surah),
                    Some(Page::Home(home)) => home.selected(),
                    _ => None,
                };
                self.pages.push(Page::Listen(Browser::new(
                    &self.profile,
                    self.language,
                    self.offline,
                    preferred,
                )?));
                return Ok(Effect::None);
            }
            if key.code == KeyCode::Char('i') {
                if let Some(p) = &self.playback {
                    self.pages.push(text_page(
                        "audio-source",
                        format!("{}\n{}\n{}", p.reciter, p.source, p.attribution),
                    ));
                    return Ok(Effect::None);
                }
            }
        }
        match key.code {
            KeyCode::Esc if self.pages.len() == 1 => return Ok(Effect::Quit),
            KeyCode::Esc => {
                self.pages.pop();
                self.refresh_home()?;
                return Ok(Effect::None);
            }
            _ => (),
        }

        let page = self.pages.last_mut().expect("the library page stays open");
        let next = match page {
            Page::Home(home) => match key.code {
                KeyCode::Char('/') => {
                    home.search = home.selected().map(|original| SurahSearch {
                        query: String::new(),
                        original,
                    });
                    None
                }
                KeyCode::Char('e') => Some(Page::Editions(Editions::load(&self.library, false)?)),
                KeyCode::Char('b') => {
                    let items = self.bookmarks.list()?;
                    let cursor = ListState::default().with_selected(first_index(&items));
                    Some(Page::Bookmarks(BookmarkList { items, cursor }))
                }
                KeyCode::Char('r') => {
                    *home = Home::load(&self.library, home.selected())?;
                    None
                }
                KeyCode::Enter => home
                    .selected()
                    .map(|id| open_surah(&self.library, id))
                    .transpose()?,
                code => {
                    home.move_cursor(code);
                    None
                }
            },
            Page::Editions(editions) => match key.code {
                KeyCode::Enter => {
                    if let Some(index) = editions.cursor.selected() {
                        let id = editions.choices[index]
                            .as_ref()
                            .map(|edition| edition.installation_id);
                        self.choose_edition(id)?;
                    }
                    None
                }
                KeyCode::Char('i') => editions
                    .cursor
                    .selected()
                    .and_then(|index| editions.choices[index].as_ref())
                    .map(|edition| text_page("details", edition_details(&self.messages, edition))),
                code => {
                    move_cursor(&mut editions.cursor, editions.choices.len(), code);
                    None
                }
            },
            Page::Bookmarks(bookmarks) => match key.code {
                KeyCode::Enter => bookmarks
                    .cursor
                    .selected()
                    .map(|index| open_bookmark(&self.bookmarks, &bookmarks.items[index].0))
                    .transpose()?,
                code => {
                    move_cursor(&mut bookmarks.cursor, bookmarks.items.len(), code);
                    None
                }
            },
            Page::Reading(reading) => match key.code {
                KeyCode::Char('t') if reading.bookmark.is_none() => {
                    Some(Page::Editions(Editions::load(&self.library, true)?))
                }
                KeyCode::Char('a') => Some(text_page(
                    "sources",
                    source_details(&self.messages, reading),
                )),
                KeyCode::Char('m') => {
                    reading.input = Some(ReadingInput::Bookmark(String::new()));
                    None
                }
                KeyCode::Char('g') if reading.bookmark.is_none() => {
                    reading.input = Some(ReadingInput::Jump(String::new()));
                    None
                }
                KeyCode::Char('y') => {
                    self.notice = Some(self.messages.text("copy-sent").into_owned());
                    return Ok(Effect::Copy(reading.verse().text().to_owned()));
                }
                code => {
                    reading.scroll.move_page(code);
                    if reading.bookmark.is_none() {
                        reading.move_ayah(code);
                    }
                    None
                }
            },
            Page::Listen(_) => unreachable!("recording keys handled above"),
            Page::Text(text) => {
                text.scroll.move_in_text(key.code);
                None
            }
        };
        self.pages.extend(next);
        Ok(Effect::None)
    }

    fn refresh_home(&mut self) -> StoreResult<()> {
        if let Some(Page::Home(home)) = self.pages.last_mut() {
            *home = Home::load(&self.library, home.selected())?;
        }
        Ok(())
    }

    fn choose_edition(&mut self, id: Option<i64>) -> StoreResult<()> {
        let selected = if let Some(id) = id {
            Some(self.library.select(id)?)
        } else {
            self.library.clear_translation()?;
            None
        };
        self.pages.pop();
        if let Some(Page::Reading(reading)) = self.pages.last_mut() {
            reading.translation = selected
                .map(|edition| {
                    OpenedEdition::open(EditionSource::Installed(edition), EditionKind::Translation)
                })
                .transpose()?;
            reading.translation_error = None;
            reading.scroll.offset = 0;
        }
        self.refresh_home()
    }
}

fn edit_reading(
    reading: &mut Reading,
    bookmarks: &Bookmarks,
    messages: &Messages,
    key: KeyCode,
) -> StoreResult<Option<String>> {
    let total = reading.total();
    let input = reading.input.as_mut().expect("reader input is open");
    match (key, input) {
        (KeyCode::Esc, _) => reading.input = None,
        (KeyCode::Enter, ReadingInput::Jump(text)) => match text.trim().parse::<u16>() {
            Ok(ayah) if (1..=total).contains(&ayah) => {
                reading.set_ayah(ayah);
                reading.input = None;
            }
            _ => {
                let notice = messages.format("invalid-ayah", &[("total", &total.to_string())]);
                return Ok(Some(notice.into_owned()));
            }
        },
        (KeyCode::Enter, ReadingInput::Bookmark(name)) => {
            let name = name.clone();
            bookmarks.save_verse(
                &name,
                reading.verse().reference(),
                &reading.arabic,
                reading.translated().map(|(edition, _)| edition),
            )?;
            reading.input = None;
            let notice = messages.format("bookmark-saved", &[("name", &name)]);
            return Ok(Some(notice.into_owned()));
        }
        (code, ReadingInput::Bookmark(text) | ReadingInput::Jump(text)) => {
            edit_input(text, code);
        }
    }
    Ok(None)
}

fn edit_input(text: &mut String, code: KeyCode) -> bool {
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

fn open_surah(library: &Library, surah: SurahId) -> StoreResult<Page> {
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
    Ok(Page::Reading(Box::new(Reading {
        arabic,
        translation,
        translation_error,
        surah,
        ayah: 1,
        bookmark: None,
        input: None,
        scroll: Scroll::default(),
    })))
}

fn open_bookmark(bookmarks: &Bookmarks, name: &str) -> StoreResult<Page> {
    let opened = bookmarks.open(name)?;
    Ok(Page::Reading(Box::new(Reading {
        arabic: opened.arabic,
        translation: opened.translation,
        translation_error: None,
        surah: opened.reference.surah(),
        ayah: opened.reference.ayah(),
        bookmark: Some(name.to_owned()),
        input: None,
        scroll: Scroll::default(),
    })))
}

fn first_index<T>(items: &[T]) -> Option<usize> {
    (!items.is_empty()).then_some(0)
}

pub(super) fn move_cursor(cursor: &mut ListState, len: usize, key: KeyCode) {
    let Some(index) = cursor.selected() else {
        return;
    };
    let last = len - 1;
    let next = match key {
        KeyCode::Up => index.saturating_sub(1),
        KeyCode::Down => (index + 1).min(last),
        KeyCode::PageUp => index.saturating_sub(10),
        KeyCode::PageDown => (index + 10).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return,
    };
    cursor.select(Some(next));
}
