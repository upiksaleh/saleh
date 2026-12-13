use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use ratatui::{layout::Rect, style::Style, text::Line};
use saleh_reader::{EditionKind, SurahId, Verse};

use crate::bookmarks::{Bookmarks, LastRead, OpenedEdition};
use crate::editions::Library;
use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::palette::Item;
use crate::tui::sections::{Section, settings::reader_details};
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Ui,
    layout::{below, left_of, right_of, top},
    list::ListCursor,
    text_view::{shorten, width},
};

/// How long a manual move keeps Follow from moving the active ayah.
const FOLLOW_HOLD: Duration = Duration::from_secs(4);
/// The navigator shows from 120 terminal columns; the shell keeps two on each side.
const NAVIGATOR_MIN_COLS: u16 = 116;
const NAVIGATOR_COLS: u16 = 25;
const COLUMN_MAX_COLS: u16 = 78;
/// The marker, the ayah number, and the bookmark mark before the text.
const GUTTER_COLS: u16 = 5;
/// The reader area of a 50-column terminal; narrower ones drop the side margins.
const FULL_WIDTH_BELOW_COLS: u16 = 46;
/// The reader area of a 14-row terminal; shorter ones drop the blank row under the heading.
const GAP_MIN_ROWS: u16 = 12;
// Widths of the reading column at 60, 70, and 46 terminal columns.
const MEANING_MIN_COLS: u16 = 56;
const MODE_CHIP_MIN_COLS: u16 = 66;
const POSITION_LABEL_MIN_COLS: u16 = 42;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub(in crate::tui) enum TextMode {
    #[default]
    Both,
    Arabic,
    Translation,
}

impl TextMode {
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Arabic,
            Self::Arabic => Self::Translation,
            Self::Translation => Self::Both,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Both => "arabic-translation",
            Self::Arabic => "arabic",
            Self::Translation => "translation",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Both, Self::Arabic, Self::Translation]
            .into_iter()
            .find(|mode| mode.id() == id)
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Both => "text-mode-both",
            Self::Arabic => "text-mode-arabic",
            Self::Translation => "text-mode-translation",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Arabic,
    Translation,
    Note,
    Gap,
}

/// Every ayah of the open range laid out at one width, so a frame only draws what shows.
struct Laid {
    key: (u16, TextMode, String),
    lines: Vec<(u16, Kind, Line<'static>)>,
    starts: Vec<usize>,
}

pub(in crate::tui) struct Reading {
    pub arabic: OpenedEdition,
    pub translation: Option<OpenedEdition>,
    pub translation_error: Option<String>,
    pub surah: SurahId,
    pub ayah: u16,
    pub bookmark: Option<String>,
    pub ayahs: ListCursor,
    pub mode: TextMode,
    pub navigator: bool,
    pub follow: bool,
    /// The ayah the reciter is on when the recitation plays this surah.
    pub recited: Option<u16>,
    /// Ayahs of the open surah that have a bookmark.
    pub marked: BTreeSet<u16>,
    held: Option<Instant>,
    /// Lines scrolled away from the active ayah's place in the upper third.
    offset: isize,
    /// Ayahs that started on screen in the last frame, used as one page.
    page: u16,
    laid: Option<Laid>,
}

impl Reading {
    fn new(
        arabic: OpenedEdition,
        translation: Option<OpenedEdition>,
        translation_error: Option<String>,
        surah: SurahId,
        bookmark: Option<(String, u16)>,
    ) -> Self {
        let (bookmark, ayah, selected) = match bookmark {
            Some((name, ayah)) => (Some(name), ayah, None),
            None => (None, 1, Some(0)),
        };
        Self {
            arabic,
            translation,
            translation_error,
            surah,
            ayah,
            bookmark,
            ayahs: ListCursor::new(selected),
            mode: TextMode::default(),
            navigator: true,
            follow: false,
            recited: None,
            marked: BTreeSet::new(),
            held: None,
            offset: 0,
            page: 1,
            laid: None,
        }
    }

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
        Ok(Self::new(
            arabic,
            translation,
            translation_error,
            surah,
            None,
        ))
    }

    /// Opens the last reading position in the editions it was read in, or in
    /// the active editions when those are no longer installed.
    pub fn open_last(last: &LastRead, library: &Library) -> StoreResult<Self> {
        let (surah, ayah) = (last.verse.surah(), last.verse.ayah());
        let mut reading = match last.reopen() {
            Ok(opened) => Self::new(
                opened.arabic,
                opened.translation,
                None,
                opened.reference.surah(),
                None,
            ),
            Err(_) => Self::open(library, SurahId::try_from(surah)?)?,
        };
        reading.set_ayah(ayah);
        Ok(reading)
    }

    pub fn open_bookmark(bookmarks: &Bookmarks, name: &str) -> StoreResult<Self> {
        let opened = bookmarks.open(name)?;
        Ok(Self::new(
            opened.arabic,
            opened.translation,
            None,
            opened.reference.surah(),
            Some((name.to_owned(), opened.reference.ayah())),
        ))
    }

    pub fn total(&self) -> u16 {
        self.arabic
            .reader
            .edition()
            .numbering
            .verse_count(self.surah)
    }

    fn verses(&self) -> &[Verse] {
        self.arabic
            .reader
            .surah(self.surah)
            .expect("the reader contains the open surah")
            .verses()
    }

    pub fn verse(&self) -> &Verse {
        &self.verses()[usize::from(self.ayah - 1)]
    }

    fn translation_of(&self, verse: &Verse) -> Option<&Verse> {
        self.translation
            .as_ref()?
            .reader
            .verse(verse.reference())
            .ok()
    }

    pub fn translated(&self) -> Option<(&OpenedEdition, &Verse)> {
        let edition = self.translation.as_ref()?;
        let verse = edition.reader.verse(self.verse().reference()).ok()?;
        Some((edition, verse))
    }

    /// The ayahs this page shows: the whole surah, or the one a bookmark cites.
    fn range(&self) -> std::ops::RangeInclusive<u16> {
        if self.bookmark.is_some() {
            self.ayah..=self.ayah
        } else {
            1..=self.total()
        }
    }

    pub fn move_ayah(&mut self, key: KeyCode) {
        let page = self.page.max(1);
        let ayah = match key {
            KeyCode::Up | KeyCode::Left => self.ayah.saturating_sub(1).max(1),
            KeyCode::Down | KeyCode::Right => (self.ayah + 1).min(self.total()),
            KeyCode::PageUp => self.ayah.saturating_sub(page).max(1),
            KeyCode::PageDown => self.ayah.saturating_add(page).min(self.total()),
            KeyCode::Home => 1,
            KeyCode::End => self.total(),
            _ => return,
        };
        self.hold();
        self.set_ayah(ayah);
    }

    pub fn set_ayah(&mut self, ayah: u16) {
        if self.bookmark.is_none() && (1..=self.total()).contains(&ayah) {
            self.ayahs.select(Some(usize::from(ayah - 1)));
            if self.ayah != ayah {
                self.ayah = ayah;
            }
            self.offset = 0;
        }
    }

    /// Opens another surah in the same editions at its first ayah.
    pub fn change_surah(&mut self, surah: SurahId) -> StoreResult<()> {
        self.arabic.reader.surah(surah)?;
        self.surah = surah;
        self.ayah = 1;
        self.ayahs = ListCursor::new(Some(0));
        self.offset = 0;
        self.recited = None;
        self.laid = None;
        Ok(())
    }

    /// Keeps Follow from moving the active ayah for a moment after the reader moves it.
    pub fn hold(&mut self) {
        self.held = Some(Instant::now());
    }

    pub fn toggle_follow(&mut self) -> bool {
        self.follow = !self.follow;
        self.held = None;
        self.follow
    }

    /// Moves the active ayah to the one being recited, unless the reader just moved it.
    pub fn follow_recitation(&mut self, ayah: u16, now: Instant) -> bool {
        let held = self
            .held
            .is_some_and(|held| now.saturating_duration_since(held) < FOLLOW_HOLD);
        if !self.follow || held || ayah == self.ayah || self.bookmark.is_some() {
            return false;
        }
        self.set_ayah(ayah);
        true
    }

    fn mode(&self) -> TextMode {
        if self.translated().is_none() {
            TextMode::Arabic
        } else {
            self.mode
        }
    }

    fn layout(&mut self, ui: &Ui<'_, '_, '_>, cols: u16) {
        let mode = self.mode();
        let edition = |e: &OpenedEdition| {
            let edition = e.reader.edition();
            format!("{}@{}", edition.id, edition.revision)
        };
        let key = (
            cols,
            mode,
            format!(
                "{}:{}:{}:{}",
                self.surah.number(),
                self.bookmark.as_deref().unwrap_or_default(),
                edition(&self.arabic),
                self.translation.as_ref().map(edition).unwrap_or_default(),
            ),
        );
        if self.laid.as_ref().is_some_and(|laid| laid.key == key) {
            return;
        }
        let mut lines = Vec::new();
        let mut starts = Vec::new();
        for ayah in self.range() {
            starts.push(lines.len());
            let verse = &self.verses()[usize::from(ayah - 1)];
            if mode != TextMode::Translation {
                for line in ui.layout.lines(verse.text(), cols, true) {
                    lines.push((ayah, Kind::Arabic, line));
                }
            }
            let translated = (mode != TextMode::Arabic)
                .then(|| self.translation_of(verse))
                .flatten();
            if let Some(translated) = translated {
                for line in ui.layout.lines(translated.text(), cols, false) {
                    lines.push((ayah, Kind::Translation, line));
                }
                if let Some(notes) = translated.footnotes() {
                    for line in ui.layout.lines(notes, cols, false) {
                        lines.push((ayah, Kind::Note, line));
                    }
                }
            }
            lines.push((ayah, Kind::Gap, Line::default()));
        }
        self.laid = Some(Laid { key, lines, starts });
    }

    fn heading(&self, ui: &mut Ui<'_, '_, '_>, row: Rect) {
        let m = ui.messages;
        let total = self.total();
        let position = if row.width >= POSITION_LABEL_MIN_COLS {
            m.format(
                "ayah-position",
                &[
                    ("ayah", &self.ayah.to_string()),
                    ("total", &total.to_string()),
                ],
            )
            .into_owned()
        } else {
            format!("{}/{total}", self.ayah)
        };
        let position_cols = width(&position);
        ui.label(right_of(row, position_cols), &position, ui.styles.muted);
        let mut right = position_cols;
        if row.width >= MODE_CHIP_MIN_COLS {
            let chip = format!(" {} ", self.mode_label(m));
            let cols = width(&chip);
            right += 3 + cols;
            let at = right_of(row, right);
            ui.chip(at, CommandId::TextMode, &chip, ui.styles.surface);
        }
        let name_area = left_of(row, row.width.saturating_sub(right + 2));
        let name = surahs::name(self.surah);
        ui.label(name_area, name, BOLD);
        if row.width >= MEANING_MIN_COLS {
            let entry = surahs::metadata(self.surah);
            let meaning = if m.indonesian() {
                entry.meaning_id
            } else {
                entry.meaning_en
            };
            let name_cols = width(name);
            let rest = Rect {
                x: name_area.x + name_cols + 1,
                width: name_area.width.saturating_sub(name_cols + 1),
                ..name_area
            };
            ui.label(rest, &format!("· {meaning}"), ui.styles.muted);
        }
    }

    fn mode_label(&self, m: &Messages) -> String {
        let language = self
            .translated()
            .map(|(edition, _)| edition.reader.edition().language.to_uppercase());
        let arabic = m.text("text-arabic");
        match (self.mode(), language) {
            (TextMode::Both, Some(language)) => format!("{arabic} + {language}"),
            (TextMode::Translation, Some(language)) => language,
            _ => arabic.into_owned(),
        }
    }

    fn notices(&self, m: &Messages) -> Vec<(String, Notice)> {
        let mut notices = Vec::new();
        if let Some(bookmark) = &self.bookmark {
            notices.push((
                m.format("bookmark-reading", &[("name", bookmark)])
                    .into_owned(),
                Notice::Accent,
            ));
        }
        if let Some(error) = &self.translation_error {
            notices.push((error.clone(), Notice::Error));
        } else if self.translation.is_some() && self.translated().is_none() {
            notices.push((m.text("no-coverage").into_owned(), Notice::Warn));
        }
        notices
    }

    fn navigator(&mut self, ui: &mut Ui<'_, '_, '_>, rail: Rect) {
        let m = ui.messages;
        let total = usize::from(self.total());
        ui.label(
            top(rail, 1),
            &format!("{} · {}", m.text("ayahs"), surahs::name(self.surah)),
            ui.styles.muted.patch(BOLD),
        );
        let body = below(rail, 2);
        ui.focus_area(body, Focus::List);
        let verses = self.verses();
        let snippets: Vec<String> = verses
            .iter()
            .map(|verse| {
                self.translation_of(verse)
                    .map_or_else(|| verse.text().to_owned(), |t| t.text().to_owned())
            })
            .collect();
        let arabic = self.translated().is_none();
        ui.list_with(
            body,
            &mut self.ayahs,
            total,
            true,
            |ui, row, index, selected| {
                let ayah = index as u16 + 1;
                let tint = |style: Style| {
                    if selected {
                        ui.styles.selected.patch(Style {
                            fg: style.fg,
                            ..Style::new()
                        })
                    } else {
                        style
                    }
                };
                let (number, text) = if selected {
                    (tint(ui.styles.accent), ui.styles.selected)
                } else {
                    (ui.styles.muted, ui.styles.muted)
                };
                if selected {
                    ui.label(top(row, 1), ui.styles.icons.cursor, number);
                }
                let cols = row.width;
                let at = |x: u16| Rect::new(row.x + x, row.y, cols.saturating_sub(x), 1);
                ui.label(at(1), &format!("{ayah:>3}"), number);
                let snippet = at(5);
                if arabic {
                    let style = tint(ui.styles.arabic_dim);
                    ui.arabic(snippet, &snippets[index], style);
                } else {
                    ui.label(
                        snippet,
                        &shorten(&snippets[index], snippet.width.saturating_sub(1)),
                        text,
                    );
                }
                Some(RowId::Ayah(ayah))
            },
        );
    }

    fn verses_area(&mut self, ui: &mut Ui<'_, '_, '_>, body: Rect) {
        let free = self.bookmark.is_none();
        // Narrow terminals give the whole width to the text; wider ones centre a column.
        let (column, x) = if body.width < FULL_WIDTH_BELOW_COLS {
            (body.width, body.x)
        } else {
            let column = body.width.saturating_sub(2).min(COLUMN_MAX_COLS);
            (
                column,
                body.x + (body.width.saturating_sub(column) / 2).max(1),
            )
        };
        let column_area = Rect::new(
            x,
            body.y,
            column.min(body.right().saturating_sub(x)),
            body.height,
        );
        let text_cols = column_area.width.saturating_sub(GUTTER_COLS);
        ui.focus_area(body, Focus::Text);
        if text_cols == 0 || body.height == 0 {
            return;
        }
        self.layout(ui, text_cols);
        let laid = self.laid.as_ref().expect("the reader laid out its ayahs");
        let first_ayah = *self.range().start();
        let active = usize::from(self.ayah - first_ayah);
        let height = usize::from(body.height);
        let anchored = laid.starts[active].saturating_sub(height / 3);
        let last = laid.lines.len().saturating_sub(height);
        let first = anchored.saturating_add_signed(self.offset).min(last);
        // Keep the offset to what the lines allow, so scrolling back takes effect at once.
        self.offset = first as isize - anchored as isize;

        let mut shown = 0;
        for (y, index) in (body.y..body.bottom()).zip(first..laid.lines.len()) {
            let (ayah, kind, line) = &laid.lines[index];
            let ayah = *ayah;
            if *kind == Kind::Gap {
                continue;
            }
            let on = ayah == self.ayah;
            let row = Rect::new(column_area.x, y, column_area.width, 1);
            let starts = laid.starts[usize::from(ayah - first_ayah)] == index;
            if starts {
                shown += 1;
                let style = if on {
                    ui.styles.accent.patch(BOLD)
                } else {
                    ui.styles.faint
                };
                ui.label(
                    Rect {
                        x: row.x + 1,
                        width: 3,
                        ..row
                    },
                    &format!("{ayah:>3}"),
                    style,
                );
                if self.marked.contains(&ayah) {
                    ui.label(
                        Rect {
                            x: row.x + 4,
                            width: 1,
                            ..row
                        },
                        ui.styles.icons.bookmark,
                        ui.styles.ok,
                    );
                }
            }
            if on {
                ui.label(left_of(row, 1), ui.styles.icons.cursor, ui.styles.accent);
            } else if self.recited == Some(ayah) {
                ui.label(left_of(row, 1), ui.styles.icons.recitation, ui.styles.ok);
            }
            let style = match (kind, on) {
                (Kind::Arabic, true) => ui.styles.arabic,
                (Kind::Arabic, false) => ui.styles.arabic_dim,
                (Kind::Translation, true) => Style::new(),
                (Kind::Translation, false) => ui.styles.muted,
                _ => ui.styles.faint,
            };
            let text = Rect {
                x: row.x + GUTTER_COLS,
                width: text_cols,
                ..row
            };
            ui.line(text, line.clone(), style);
            if free {
                ui.verse_row(row, RowId::Ayah(ayah));
            }
        }
        self.page = shown.max(1);
    }
}

#[derive(Clone, Copy)]
enum Notice {
    Accent,
    Warn,
    Error,
}

impl Section for Reading {
    fn title(&self) -> &'static str {
        "reading"
    }

    fn palette_items(&self, items: &mut Vec<Item>, messages: &Messages) {
        if self.bookmark.is_none() {
            items.push(Item::recent_ayah(self.verse().reference(), messages));
        }
    }

    fn preferred_focus(&self) -> Focus {
        Focus::Text
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, _wide: bool) {
        let m = ui.messages;
        let free = self.bookmark.is_none();
        let main = if free && self.navigator && area.width >= NAVIGATOR_MIN_COLS {
            let (rail, main) = ui.split(area, NAVIGATOR_COLS);
            self.navigator(ui, rail);
            main
        } else {
            area
        };
        self.heading(ui, top(main, 1));
        let notices = self.notices(m);
        let mut rows = 1;
        for (text, notice) in &notices {
            let style = match notice {
                Notice::Accent => ui.styles.accent,
                Notice::Warn => ui.styles.warn,
                Notice::Error => ui.styles.error,
            };
            ui.label(below(main, rows), text, style);
            rows += 1;
        }
        // One blank row separates the heading and notices from the ayahs, except on the
        // shortest terminals, where that row goes to the text.
        let gap = u16::from(main.height >= GAP_MIN_ROWS);
        self.verses_area(ui, below(main, rows + gap));
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Ayah(ayah) => {
                self.hold();
                self.set_ayah(*ayah);
                true
            }
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        match panel {
            Focus::List => {
                let total = self.total();
                self.ayahs.scroll(usize::from(total), delta);
            }
            Focus::Text if self.bookmark.is_some() => self.offset += delta,
            Focus::Text => {
                let key = if delta < 0 {
                    KeyCode::Up
                } else {
                    KeyCode::Down
                };
                self.move_ayah(key);
            }
            _ => (),
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if !matches!(focus, Some(Focus::List | Focus::Text)) {
            return;
        }
        if self.bookmark.is_some() {
            let page = isize::try_from(self.page.max(1)).unwrap_or(1) * 3;
            match key {
                KeyCode::Up => self.offset -= 1,
                KeyCode::Down => self.offset += 1,
                KeyCode::PageUp => self.offset -= page,
                KeyCode::PageDown => self.offset += page,
                KeyCode::Home => self.offset = 0,
                _ => (),
            }
        } else {
            self.move_ayah(key);
        }
    }
}

pub(in crate::tui) fn source_details(messages: &Messages, reading: &Reading) -> String {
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
