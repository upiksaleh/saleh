//! My catalog from the Listen and Read pages.

use saleh_catalog::VerseSpan;

use crate::catalogs::mine::{self, Added, Saved};
use crate::catalogs::now;
use crate::catalogs::store::Store;
use crate::profile::StoreResult;
use crate::tui::sections::Page;
use crate::tui::sections::listen::{Removing, Saving};

use super::App;

impl App {
    fn mine_store(&self) -> StoreResult<Store> {
        Store::open(&self.profile)
    }

    fn reload_mine(&mut self) -> StoreResult<()> {
        for layer in &mut self.pages {
            if let Page::Listen(browser) = &mut layer.content {
                browser.reload_mine(&self.messages)?;
            }
        }
        Ok(())
    }

    /// Save the selected reciter or catalog entry to My catalog.
    pub(in crate::tui) fn save_to_mine(&mut self) -> StoreResult<()> {
        let saving = match &self.current().content {
            Page::Listen(browser) => browser.saving(),
            _ => None,
        };
        let Some(saving) = saving else {
            return Ok(());
        };
        let mut store = self.mine_store()?;
        let (saved, title) = match saving {
            Saving::Copy { catalog, entry } => {
                let title = entry.title(self.language.code());
                (mine::copy(&mut store, &catalog, &entry, now())?, title)
            }
            Saving::Favorite(recitation) => {
                let title = recitation.reciter.name.clone();
                let saved = mine::favorite(&mut store, &recitation, self.language.code(), now())?;
                (saved, title)
            }
        };
        let key = match saved {
            Saved::Added(_) => "mine-saved",
            Saved::Already(_) => "mine-already",
        };
        let text = self.messages.format(key, &[("title", &title)]).into_owned();
        self.notify(text);
        self.reload_mine()
    }

    /// Add the selected reciter, surah or recording to the playlist of My catalog.
    pub(in crate::tui) fn add_to_playlist(&mut self) -> StoreResult<()> {
        let item = match &self.current().content {
            Page::Listen(browser) => browser.playlist_item(),
            _ => None,
        };
        let Some((item, label)) = item else {
            return Ok(());
        };
        let title = self.messages.text("mine-playlist").into_owned();
        let added = mine::add_to_playlist(&mut self.mine_store()?, None, &title, item, now())?;
        self.notify_added(&added, &label);
        self.reload_mine()
    }

    /// Add the open verse to the reading list of My catalog.
    pub(in crate::tui) fn add_to_reading_list(&mut self) -> StoreResult<()> {
        let Page::Reading(reading) = &self.current().content else {
            return Ok(());
        };
        let verse = reading.verse().reference();
        let label = format!(
            "{} {}:{}",
            crate::tui::surahs::name(verse.surah()),
            verse.surah().number(),
            verse.ayah()
        );
        let span = VerseSpan {
            first: verse,
            last: verse,
        };
        let title = self.messages.text("mine-reading-list").into_owned();
        let added =
            mine::add_to_reading_list(&mut self.mine_store()?, None, &title, span, None, now())?;
        self.notify_added(&added, &label);
        self.reload_mine()
    }

    fn notify_added(&mut self, added: &Added, label: &str) {
        let key = if added.already {
            "mine-in-list"
        } else {
            "mine-added"
        };
        let text = self
            .messages
            .format(key, &[("item", label), ("list", &added.title)])
            .into_owned();
        self.notify(text);
    }

    /// Take the selected entry, or playlist item, out of My catalog.
    pub(in crate::tui) fn remove_from_mine(&mut self) -> StoreResult<()> {
        let removing = match &self.current().content {
            Page::Listen(browser) => browser.removing(),
            _ => None,
        };
        let Some(removing) = removing else {
            return Ok(());
        };
        let mut store = self.mine_store()?;
        let title = match removing {
            Removing::Entry { id, title } => {
                mine::remove(&mut store, &id, now())?;
                title
            }
            Removing::Item { list, index, title } => {
                mine::remove_item(&mut store, &list, index, now())?;
                title
            }
        };
        let text = self
            .messages
            .format("mine-removed", &[("title", &title)])
            .into_owned();
        self.notify(text);
        self.reload_mine()
    }
}
