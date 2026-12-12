use std::fmt::Write as _;

use crossterm::event::KeyCode;
use ratatui::{layout::Rect, text::Line};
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
use crate::tui::ui::{
    Button, Ui, button_rows,
    layout::{above, below, bottom, centered, left_of, right_of, top},
    list::{ListCursor, ListRow},
    text_view::Scroll,
};

pub(in crate::tui) struct Reading {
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

    /// Opens the last reading position in the editions it was read in, or in
    /// the active editions when those are no longer installed.
    pub fn open_last(last: &LastRead, library: &Library) -> StoreResult<Self> {
        let (surah, ayah) = (last.verse.surah(), last.verse.ayah());
        let mut reading = match last.reopen() {
            Ok(opened) => Self {
                arabic: opened.arabic,
                translation: opened.translation,
                translation_error: None,
                surah: opened.reference.surah(),
                ayah: 1,
                bookmark: None,
                ayahs: ListCursor::new(Some(0)),
                scroll: Scroll::default(),
            },
            Err(_) => Self::open(library, SurahId::try_from(surah)?)?,
        };
        reading.set_ayah(ayah);
        Ok(reading)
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

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, wide: bool) {
        let m = ui.messages;
        let free = self.bookmark.is_none();
        let total = self.total();
        let (rail, main) = if wide && free {
            let (rail, main) = ui.split(area, 23);
            (Some(rail), main)
        } else {
            (None, area)
        };
        let main = centered(main, 74);
        let small = main.width < 44;
        let heading = if small {
            format!(
                "{}:{} {}",
                self.surah.number(),
                self.ayah,
                surahs::name(self.surah)
            )
        } else {
            let position = m.format(
                "ayah-position",
                &[
                    ("ayah", &self.ayah.to_string()),
                    ("total", &total.to_string()),
                ],
            );
            format!("{}  ·  {position}", surahs::name(self.surah))
        };

        let mut actions = Vec::new();
        if free {
            actions.push(Button::new(CommandId::PreviousAyah, "‹"));
            actions.push(Button::new(CommandId::NextAyah, "›"));
        }
        if wide {
            if free {
                actions.push(Button::new(CommandId::Translations, m.text("translation")));
            }
            actions.extend([
                Button::new(CommandId::Bookmark, m.text("action-bookmark")),
                Button::with_title(CommandId::Sources, m),
                Button::new(CommandId::Copy, m.text("copy")),
            ]);
        } else {
            actions.push(Button::with_title(CommandId::SelectionActions, m));
        }
        actions.push(Button::with_title(CommandId::Back, m));
        let action_height = button_rows(main.width, &actions);

        let title = top(main, 1);
        if free {
            let ayahs = Button::new(CommandId::Ayahs, m.text("action-ayah"));
            ui.panel_title(
                left_of(title, title.width.saturating_sub(ayahs.width() + 1)),
                &heading,
                Focus::Text,
                true,
            );
            ui.button(right_of(title, ayahs.width()), &ayahs);
        } else {
            ui.panel_title(title, &heading, Focus::Text, true);
        }
        let space = u16::from(self.bookmark.is_some());
        if let Some(bookmark) = &self.bookmark {
            ui.label(
                below(main, 1),
                &m.format("bookmark-reading", &[("name", bookmark)]),
                ui.styles.accent,
            );
        }

        let text = above(below(main, 1 + space), action_height);
        let width = text.width.saturating_sub(1);
        let mut lines = Vec::new();
        if text.height >= 13 {
            lines.push(((0, 0), Line::default()));
        }
        let layout = ui.layout;
        let laid_out = |block, text, arabic| {
            layout
                .anchored_lines(text, width, arabic)
                .into_iter()
                .map(move |(start, line)| ((block, start), line))
        };
        lines.extend(
            laid_out(1, self.verse().text(), true)
                .map(|(anchor, line)| (anchor, line.style(ui.styles.arabic))),
        );
        if let Some((source, verse)) = self.translated() {
            let language = source.reader.edition().language.to_uppercase();
            let label = format!("{} · {language}", m.text("translation"));
            lines.extend([
                ((2, 0), Line::default()),
                ((3, 0), Line::styled(label, ui.styles.accent)),
            ]);
            lines.extend(laid_out(4, verse.text(), false));
            if let Some(notes) = verse.footnotes() {
                lines.extend([
                    ((5, 0), Line::default()),
                    (
                        (6, 0),
                        Line::styled(m.text("footnotes").into_owned(), ui.styles.accent),
                    ),
                ]);
                lines.extend(laid_out(7, notes, false));
            }
        } else if let Some(message) = self
            .translation_error
            .as_ref()
            .map(|s| s.as_str().into())
            .or_else(|| self.translation.is_some().then(|| m.text("no-coverage")))
        {
            lines.push(((2, 0), Line::default()));
            let style = if self.translation_error.is_some() {
                ui.styles.error
            } else {
                ui.styles.warn
            };
            lines.extend(
                laid_out(4, &message, false).map(|(anchor, line)| (anchor, line.style(style))),
            );
        }
        ui.scrolled(text, lines, &mut self.scroll);
        ui.buttons(bottom(main, action_height), &actions);

        if let Some(rail) = rail {
            ui.panel_title(rail, &m.text("ayahs"), Focus::List, true);
            let source_rows = if rail.height >= 15 { 5 } else { 0 };
            ui.list(
                above(below(rail, 1), source_rows),
                &mut self.ayahs,
                usize::from(total),
                true,
                |index| {
                    let ayah = index as u16 + 1;
                    ListRow::new(RowId::Ayah(ayah), format!("{ayah:>3}"))
                },
            );
            if source_rows > 0 {
                let source = bottom(rail, source_rows);
                ui.rule(top(source, 1));
                ui.label(
                    below(source, 1),
                    &m.text("reading-sources"),
                    ui.styles.accent,
                );
                ui.label(
                    below(source, 2),
                    &self.arabic.reader.edition().attribution.publisher,
                    ui.styles.arabic_dim,
                );
                if let Some((translation, _)) = self.translated() {
                    let reader = &translation.reader;
                    let translator = reader
                        .translator()
                        .unwrap_or(&reader.edition().attribution.publisher);
                    ui.paragraph(below(source, 3), translator, ui.styles.muted);
                }
            }
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Ayah(ayah) => {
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
            Focus::Text => self.scroll.scroll(delta),
            _ => (),
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if matches!(focus, Some(Focus::List | Focus::Text)) {
            self.scroll.navigate(key, self.bookmark.is_some());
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
