use std::collections::BTreeSet;
use std::time::Instant;

use saleh_reader::SurahId;

use crate::profile::StoreResult;
use crate::tui::hit::Layer;
use crate::tui::sections::{Page, quran::Reading};

use super::App;

impl App {
    /// Opens a reading page with the text view, navigator, and marks the reader uses now.
    pub(super) fn push_reading(&mut self, mut reading: Reading) {
        reading.mode = self.text_mode;
        reading.navigator = self.navigator;
        reading.marked = self.marked_ayahs(reading.surah);
        self.pages
            .push(Layer::new(Page::Reading(Box::new(reading))));
        self.invalidate_frame();
    }

    fn marked_ayahs(&self, surah: SurahId) -> BTreeSet<u16> {
        self.bookmarks
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, bookmark)| bookmark.surah() == u16::from(surah.number()))
            .map(|(_, bookmark)| bookmark.ayah())
            .collect()
    }

    pub(super) fn refresh_reading_marks(&mut self) {
        let surah = match self.page_mut() {
            Page::Reading(reading) => reading.surah,
            _ => return,
        };
        let marked = self.marked_ayahs(surah);
        if let Page::Reading(reading) = self.page_mut() {
            reading.marked = marked;
        }
    }

    /// Changes the open reader's text view, or the default when no reader is open.
    pub(in crate::tui) fn cycle_text_mode(&mut self) {
        let mode = self.text_mode.next();
        let mode = if let Page::Reading(reading) = self.page_mut() {
            reading.mode = reading.mode.next();
            reading.mode
        } else {
            mode
        };
        self.text_mode = mode;
        self.invalidate_frame();
        self.notify(self.messages.text(mode.message()).into_owned());
        self.remember(|preferences| preferences.text_mode = Some(mode));
    }

    pub(in crate::tui) fn toggle_navigator(&mut self) {
        self.navigator = !self.navigator;
        let navigator = self.navigator;
        if let Page::Reading(reading) = self.page_mut() {
            reading.navigator = navigator;
        }
        self.invalidate_frame();
        self.remember(|preferences| preferences.navigator = Some(navigator));
    }

    pub(in crate::tui) fn change_surah(&mut self, forward: bool) -> StoreResult<()> {
        let Page::Reading(reading) = self.page_mut() else {
            return Ok(());
        };
        let number = reading.surah.number();
        let next = if forward {
            number.checked_add(1)
        } else {
            number.checked_sub(1)
        };
        let Some(surah) = next.and_then(|n| SurahId::try_from(u16::from(n)).ok()) else {
            return Ok(());
        };
        reading.change_surah(surah)?;
        self.refresh_reading_marks();
        self.invalidate_frame();
        Ok(())
    }

    pub(in crate::tui) fn toggle_follow(&mut self) {
        let Page::Reading(reading) = self.page_mut() else {
            return;
        };
        let key = if reading.toggle_follow() {
            "follow-on"
        } else {
            "follow-off"
        };
        self.notify(self.messages.text(key).into_owned());
        self.follow_recitation(Instant::now());
    }

    /// The surah and ayah the recitation is on, when its timing estimate is known.
    pub(super) fn recited_ayah(&self) -> Option<(SurahId, u16)> {
        #[cfg(test)]
        if self.test_recitation.is_some() {
            return self.test_recitation;
        }
        let surah = self.playback.as_ref()?.surah;
        Some((surah, self.player_view()?.ayah?))
    }

    /// Moves the reading page with the recitation in Follow mode. Returns whether it moved.
    pub(super) fn follow_recitation(&mut self, now: Instant) -> bool {
        match self.recited_ayah() {
            Some((surah, ayah)) => self.follow_ayah(surah, ayah, now),
            None => false,
        }
    }

    pub(super) fn follow_ayah(&mut self, surah: SurahId, ayah: u16, now: Instant) -> bool {
        match self.page_mut() {
            Page::Reading(reading) if reading.surah == surah => {
                reading.follow_recitation(ayah, now)
            }
            _ => false,
        }
    }
}
