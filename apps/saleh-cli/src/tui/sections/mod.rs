pub(super) mod listen;
pub(super) mod quran;
pub(super) mod saved;
pub(super) mod settings;
pub(super) mod settings_page;

use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use super::hit::{Focus, RowId};
use super::messages::Messages;
use super::palette::Item;
use super::ui::Ui;

use listen::Browser;
use quran::{Home, Reading};
use saved::Saved;
use settings_page::SettingsPage;

/// The active page supplies its content and handles input within the shell.
pub(super) trait Section {
    fn title(&self) -> &'static str;

    fn preferred_focus(&self) -> Focus {
        Focus::List
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, wide: bool);
    fn select_row(&mut self, row: &RowId) -> bool;
    fn scroll(&mut self, panel: Focus, delta: isize);
    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode);

    fn edit_input(&mut self, _key: KeyCode) {}

    fn palette_items(&self, _items: &mut Vec<Item>, _messages: &Messages) {}
}

pub(super) enum Page {
    Home(Box<Home>),
    Reading(Box<Reading>),
    Listen(Browser),
    Bookmarks(Saved),
    Settings(SettingsPage),
}

impl Page {
    pub fn section(&self) -> &dyn Section {
        match self {
            Self::Home(home) => home.as_ref(),
            Self::Reading(reading) => reading.as_ref(),
            Self::Listen(browser) => browser,
            Self::Bookmarks(saved) => saved,
            Self::Settings(settings) => settings,
        }
    }

    pub fn section_mut(&mut self) -> &mut dyn Section {
        match self {
            Self::Home(home) => home.as_mut(),
            Self::Reading(reading) => reading.as_mut(),
            Self::Listen(browser) => browser,
            Self::Bookmarks(saved) => saved,
            Self::Settings(settings) => settings,
        }
    }

    pub fn selected_row(&self) -> Option<RowId> {
        match self {
            Self::Home(home) => home.selected().map(RowId::Surah),
            Self::Reading(reading) => Some(RowId::Ayah(reading.ayah)),
            Self::Listen(browser) => browser.selected_row(),
            Self::Bookmarks(saved) => saved
                .selected()
                .map(|(name, _)| RowId::Bookmark(name.clone())),
            Self::Settings(settings) => settings.selected_setting().map(RowId::Setting),
        }
    }

    pub fn free_reading(&self) -> bool {
        matches!(self, Self::Reading(reading) if reading.bookmark.is_none())
    }
}
