use std::time::Duration;

use crate::audio_library::AudioLibrary;
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;
use crate::tui::player::{self, PlayerView};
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
        })
    }

    pub(in crate::tui) fn stop(&mut self) -> StoreResult<()> {
        player::stop(&mut self.playback)
    }

    pub(super) fn tick_playback(&mut self) {
        if let Some(player) = &mut self.playback {
            match player.poll() {
                Ok(false) => self.seek_info = player.seek_info().unwrap_or_default(),
                Ok(true) => self.finish_playback(self.messages.text("audio-finished").into_owned()),
                Err(error) => self.finish_playback(error.to_string()),
            }
        }
    }

    pub(super) fn start_playback(&mut self, mut player: Box<Playback>) {
        self.session = self.session.wrapping_add(1);
        self.seek_info = player.seek_info().unwrap_or_default();
        if !player.resumable {
            self.notify(self.messages.text("audio-no-revision").into_owned());
        }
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
        if let Ok(record) = AudioLibrary::last_playback(&self.profile) {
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
