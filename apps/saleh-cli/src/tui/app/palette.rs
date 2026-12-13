use saleh_reader::{SurahId, VerseRef};

use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::Layer;
use crate::tui::palette::{Action, Item, Mode, Palette};
use crate::tui::sections::{Page, Section, listen::Browser, quran::Reading, saved::Saved};
use crate::tui::theme::{ASCII, ColorLevel, Styles};
use crate::tui::ui::dialog::Dialog;

use super::{App, Effect};

impl App {
    pub(in crate::tui) fn styles(&self, color_level: ColorLevel) -> Styles {
        let mut styles = match self.dialogs.last() {
            Some(Layer {
                content: Dialog::Palette(palette),
                ..
            }) => match palette.selected() {
                Some(Action::Theme(builtin)) => builtin.theme().styles(color_level),
                _ => self.theme.styles(color_level),
            },
            _ => self.theme.styles(color_level),
        };
        if self.ascii_icons {
            styles.icons = &ASCII;
        }
        styles
    }

    pub(super) fn remember_reading(&mut self) {
        if let Page::Reading(reading) = &self.current().content {
            if reading.bookmark.is_none() {
                self.last_reading = Some(reading.verse().reference());
            }
        }
    }

    pub(in crate::tui) fn show_palette(&mut self, mode: Mode) {
        self.open_palette(mode, None);
    }

    pub(in crate::tui) fn jump_palette(&mut self) {
        if let Page::Reading(reading) = &self.current().content {
            self.open_palette(Mode::QuickOpen, Some(reading.verse().reference()));
        }
    }

    fn open_palette(&mut self, mode: Mode, jump: Option<VerseRef>) {
        if let Some(palette) = self.take_palette() {
            self.restore_palette_origin(palette);
        }
        let origin_focus = self.focus();
        let context = self.command_context();
        let mut items = Palette::command_items(&context, &self.keymap, &self.messages);
        items.extend(Palette::theme_items());
        if matches!(mode, Mode::QuickOpen) {
            items.extend(Palette::section_items(
                &context,
                &self.keymap,
                &self.messages,
            ));
        }
        let busy = self.busy();
        let preferred = self
            .pages
            .iter()
            .rev()
            .find_map(|page| match &page.content {
                Page::Home(home) => home.selected(),
                Page::Reading(reading) => Some(reading.surah),
                _ => None,
            });
        if !busy {
            self.palette_content(&mut items, preferred);
        }
        let mut palette = Palette::new(
            mode,
            items,
            preferred,
            !busy && !self.offline,
            std::mem::take(&mut self.map),
        );
        palette.origin_focus = origin_focus;
        if let Some(reference) = jump {
            palette.query = format!(":{}:", reference.surah());
        }
        palette.refresh(&self.messages);
        if let Some(reference) = jump {
            palette.select_action(&Action::ReadAyah(reference));
        }
        self.open_dialog(Dialog::Palette(Box::new(palette)));
    }

    fn palette_content(&self, items: &mut Vec<Item>, preferred: Option<SurahId>) {
        if let Some(home) = self.pages.first() {
            home.content.section().palette_items(items, &self.messages);
        }
        match &self.current().content {
            Page::Reading(reading) if reading.bookmark.is_none() => {
                reading.palette_items(items, &self.messages);
            }
            _ => {
                if let Some(reading) = self.last_reading {
                    items.push(Item::recent_ayah(reading, &self.messages));
                }
            }
        }
        if let Some(record) = self
            .last_playback
            .as_ref()
            .filter(|_| self.playback.is_none())
        {
            items.push(Item::resume(record, &self.messages));
        }
        if let Ok(bookmarks) = self.bookmarks.list() {
            Saved::new(bookmarks, None).palette_items(items, &self.messages);
        }
        if let Page::Listen(browser) = &self.current().content {
            browser.palette_items(items, &self.messages);
        } else if let Ok(browser) =
            Browser::new(&self.profile, self.language, self.offline, preferred)
        {
            browser.palette_items(items, &self.messages);
        }
    }

    fn take_palette(&mut self) -> Option<Palette> {
        if !matches!(self.dialogs.last()?.content, Dialog::Palette(_)) {
            return None;
        }
        let Dialog::Palette(palette) = self.dialogs.pop()?.content else {
            unreachable!("the top dialog is the palette");
        };
        Some(*palette)
    }

    fn restore_palette_origin(&mut self, palette: Palette) {
        let current_size = self.map.area;
        self.invalidate_frame();
        if current_size == palette.origin.area || current_size.is_empty() {
            self.map = palette.origin;
        }
        if let Some(focus) = palette.origin_focus {
            self.set_focus(focus);
        }
    }

    pub(super) fn choose_palette_item(&mut self) -> StoreResult<Effect> {
        let Some(action) = self.palette_selection() else {
            return Ok(Effect::None);
        };
        let palette = self
            .take_palette()
            .expect("the selected item belongs to the palette");
        if let Action::Command(id) = action {
            self.restore_palette_origin(palette);
            return Ok(self.dispatch(id));
        }
        self.invalidate_frame();
        if let Action::Theme(builtin) = action {
            self.theme = builtin.theme();
            self.remember(|preferences| preferences.theme = Some(builtin));
            return Ok(Effect::None);
        }
        self.open_palette_content(action)?;
        Ok(Effect::None)
    }

    fn palette_selection(&self) -> Option<Action> {
        match &self.dialogs.last()?.content {
            Dialog::Palette(palette) => palette.selected().cloned(),
            _ => None,
        }
    }

    fn open_palette_content(&mut self, action: Action) -> StoreResult<()> {
        if self.busy() {
            return Ok(());
        }
        self.dialogs.clear();
        match action {
            Action::ReadSurah(surah) => self.read_from_palette(surah, 1)?,
            Action::ReadAyah(reference) => {
                self.read_from_palette(reference.surah(), reference.ayah())?
            }
            Action::Bookmark(name) => {
                let reading = Reading::open_bookmark(&self.bookmarks, &name)?;
                self.push_reading(reading);
            }
            Action::Resume => self.resume_playback()?,
            Action::LocalReciter(name) => {
                self.show_listen()?;
                if let Page::Listen(browser) = self.page_mut() {
                    browser.open_local_reciter(&name)?;
                }
            }
            Action::CatalogReciter(code) => {
                self.show_listen()?;
                if let Page::Listen(browser) = self.page_mut() {
                    if browser.select_catalog_reciter(&code) {
                        self.browser_action(CommandId::OpenSelection)?;
                    }
                }
            }
            Action::Recording(row) => {
                self.show_listen()?;
                if let Page::Listen(browser) = self.page_mut() {
                    if browser.select_recording(&row) {
                        self.browser_action(CommandId::OpenSelection)?;
                    }
                }
            }
            Action::SearchReciters(query) => {
                self.show_listen()?;
                let messages = &self.messages;
                if let Some(Page::Listen(browser)) = self.pages.last_mut().map(|l| &mut l.content) {
                    if browser.open_reciter_search(query, messages) {
                        self.browser_action(CommandId::OpenSelection)?;
                    }
                }
            }
            Action::Theme(_) | Action::Command(_) => unreachable!("content action"),
        }
        Ok(())
    }

    fn read_from_palette(&mut self, surah: SurahId, ayah: u16) -> StoreResult<()> {
        let open_reading = self.pages.iter().rposition(|page| {
            matches!(&page.content, Page::Reading(reading) if reading.surah == surah && reading.bookmark.is_none())
        });
        if let Some(index) = open_reading {
            self.pages.truncate(index + 1);
            if let Page::Reading(reading) = self.page_mut() {
                reading.set_ayah(ayah);
            }
            return Ok(());
        }
        let mut reading = Reading::open(&self.library, surah)?;
        reading.set_ayah(ayah);
        self.push_reading(reading);
        Ok(())
    }
}
