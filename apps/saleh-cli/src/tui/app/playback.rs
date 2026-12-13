use std::time::Duration;

use saleh_reader::{EditionKind, SurahId};

use crate::audio_library::AudioLibrary;
use crate::editions::Library;
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;
use crate::tui::player::{self, PlayerView};
use crate::tui::queue::{Repeat, Track};
use crate::tui::sections::Page;
use crate::tui::surahs;
use crate::tui::ui::dialog::{Dialog, InputDialog, InputKind};

use super::App;

const SEEK_STEP: Duration = Duration::from_secs(5);

impl App {
    pub(super) fn player_view(&self) -> Option<PlayerView> {
        self.playback.as_ref().map(|p| PlayerView {
            session: self.session,
            position: p.position,
            preview: self.pointer.preview(),
            info: self.seek_info,
            paused: p.paused,
            streaming: p.streaming,
            title: format!("{} · {}", surahs::name(p.surah), p.reciter),
            surah: surahs::name(p.surah).to_owned(),
            ayah: self
                .ayah_marks
                .as_deref()
                .zip(self.seek_info.duration)
                .and_then(|(marks, duration)| estimated_ayah(marks, p.position, duration)),
            queue: self.queue.len(),
            tracks: self.track_moves(),
            repeat: self.repeat,
            speed: self.speed,
        })
    }

    pub(in crate::tui) fn stop(&mut self) -> StoreResult<()> {
        player::stop(&mut self.playback)
    }

    pub(super) fn tick_playback(&mut self) {
        if let Some(player) = &mut self.playback {
            match player.poll() {
                Ok(false) => self.seek_info = player.seek_info().unwrap_or_default(),
                Ok(true) => match self.next_queued() {
                    Some(next) => {
                        self.playback = None;
                        if let Err(error) = self.play_queued(next) {
                            self.finish_playback(error.to_string());
                        }
                    }
                    None => self.finish_playback(self.messages.text("audio-finished").into_owned()),
                },
                Err(error) => self.finish_playback(error.to_string()),
            }
        }
    }

    pub(super) fn start_playback(&mut self, mut player: Box<Playback>, track: Track) {
        self.session = self.session.wrapping_add(1);
        self.current = self.queued_position(&track);
        let applied = (self.speed - 1.0).abs() < 1e-9 || player.set_speed(self.speed).is_ok();
        let looped = self.repeat == Repeat::Off || player.set_loop(true).is_ok();
        if !(applied && looped) {
            self.notify(self.messages.text("audio-settings-failed").into_owned());
        }
        self.seek_info = player.seek_info().unwrap_or_default();
        if !player.resumable {
            self.notify(self.messages.text("audio-no-revision").into_owned());
        }
        self.ayah_marks = ayah_marks(&self.library, player.surah);
        self.playback = Some(player);
    }

    pub(in crate::tui) fn resume_playback(&mut self) -> StoreResult<()> {
        let saved = AudioLibrary::last_playback(&self.profile)?;
        self.show_listen()?;
        if let Some(record) = saved {
            if let Page::Listen(browser) = &mut self
                .pages
                .last_mut()
                .expect("the library page stays open")
                .content
            {
                browser.resume(record, &self.messages);
            }
            self.detach_starting_playback();
        }
        Ok(())
    }

    fn finish_playback(&mut self, notice: String) {
        self.playback = None;
        self.current = None;
        self.ayah_marks = None;
        if let Ok(record) = AudioLibrary::last_playback(&self.profile) {
            self.last_position = super::last_position(&self.profile, record.as_ref());
            self.last_playback = record;
        }
        self.seek_info = SeekInfo::default();
        if let Some(index) = self.dialogs.iter().position(|d| {
            matches!(
                d.content,
                Dialog::Player
                    | Dialog::Input(InputDialog {
                        kind: InputKind::Time(_),
                        ..
                    })
            )
        }) {
            self.dialogs.truncate(index);
        }
        self.notify(notice);
        self.invalidate_frame();
    }

    pub(super) fn seek_limit(&self) -> Option<Duration> {
        if self.seek_info.seekable && self.playback.is_some() {
            self.seek_info.duration
        } else {
            None
        }
    }

    pub(in crate::tui) fn seek_relative(&mut self, forward: bool) -> StoreResult<()> {
        if let Some(player) = &self.playback {
            let offset = if forward {
                player.position.saturating_add(SEEK_STEP)
            } else {
                player.position.saturating_sub(SEEK_STEP)
            };
            self.seek(self.session, offset)?;
        }
        Ok(())
    }

    pub(super) fn seek(&mut self, session: u64, offset: Duration) -> StoreResult<()> {
        if session == self.session {
            if let Some(limit) = self.seek_limit() {
                if let Some(player) = &mut self.playback {
                    if player.seek(offset.min(limit))? {
                        self.finish_playback(self.messages.text("audio-finished").into_owned());
                    }
                }
            }
        }
        Ok(())
    }
}

/// Cumulative letter counts per ayah, used to estimate the ayah being recited.
#[cfg(test)]
impl App {
    /// Stands in for a recitation of `surah` at `position`, estimated as playback does.
    pub(in crate::tui) fn recite_at(
        &mut self,
        surah: SurahId,
        position: Duration,
        duration: Duration,
        now: std::time::Instant,
    ) -> bool {
        let ayah = ayah_marks(&self.library, surah)
            .and_then(|marks| estimated_ayah(&marks, position, duration));
        self.test_recitation = ayah.map(|ayah| (surah, ayah));
        self.follow_recitation(now)
    }
}

fn ayah_marks(library: &Library, surah: SurahId) -> Option<Vec<u32>> {
    let (arabic, _) = library.active_sources(false).ok()?;
    let reader = arabic.open(EditionKind::ArabicText).ok()?;
    let mut total = 0;
    let marks = reader
        .surah(surah)
        .ok()?
        .verses()
        .iter()
        .map(|verse| {
            total += verse.text().chars().filter(|c| c.is_alphabetic()).count() as u32;
            total
        })
        .collect::<Vec<_>>();
    (total > 0).then_some(marks)
}

fn estimated_ayah(marks: &[u32], position: Duration, duration: Duration) -> Option<u16> {
    let total = f64::from(*marks.last()?);
    let progress = position.min(duration).as_secs_f64() / duration.as_secs_f64();
    let index = marks
        .iter()
        .position(|&mark| progress <= f64::from(mark) / total)
        .unwrap_or(marks.len() - 1);
    u16::try_from(index + 1).ok()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::estimated_ayah;

    #[test]
    fn estimates_the_ayah_from_letters_recited_so_far() {
        let marks = [10, 30, 40];
        let at = |seconds| {
            estimated_ayah(
                &marks,
                Duration::from_secs(seconds),
                Duration::from_secs(40),
            )
        };
        assert_eq!(at(0), Some(1));
        assert_eq!(at(10), Some(1));
        assert_eq!(at(11), Some(2));
        assert_eq!(at(39), Some(3));
        assert_eq!(at(90), Some(3));
    }
}
