use crate::profile::StoreResult;
use crate::tui::commands::{CommandId, TrackMoves};
use crate::tui::queue::{SPEEDS, Track, speed_label, step_speed};
use crate::tui::sections::{Page, listen::Browser};

use super::App;

impl App {
    /// Which neighbours of the playing track the queue can move to.
    pub(super) fn track_moves(&self) -> TrackMoves {
        if self.playback.is_none() {
            return TrackMoves::default();
        }
        match self.current {
            Some(index) => TrackMoves {
                previous: index > 0,
                next: index + 1 < self.queue.len(),
            },
            None => TrackMoves {
                previous: false,
                next: !self.queue.is_empty(),
            },
        }
    }

    /// The queue position that plays after the current track ends.
    pub(super) fn next_queued(&self) -> Option<usize> {
        let index = self.current?;
        (index + 1 < self.queue.len()).then_some(index + 1)
    }

    pub(in crate::tui) fn change_track(&mut self, forward: bool) -> StoreResult<()> {
        let target = match (self.current, forward) {
            (Some(index), true) => index + 1,
            (Some(index), false) => index.saturating_sub(1),
            (None, _) => 0,
        };
        if target < self.queue.len() && Some(target) != self.current {
            self.play_queued(target)?;
        }
        Ok(())
    }

    /// Opens a queued track in the background, so the page in front stays open.
    pub(super) fn play_queued(&mut self, index: usize) -> StoreResult<()> {
        let Some(track) = self.queue.get(index).cloned() else {
            return Ok(());
        };
        let mut browser = Browser::new(&self.profile, self.language, self.offline, None)?;
        browser.set_queue(&self.queue);
        self.queue_target = Some(index);
        browser.play(
            track,
            CommandId::OpenSelection,
            true,
            &self.messages,
            &mut self.playback,
        )?;
        self.starting = Some(browser);
        self.invalidate_frame();
        Ok(())
    }

    /// Where `track` stands in the queue once it starts playing.
    pub(super) fn queued_position(&mut self, track: &Track) -> Option<usize> {
        self.queue_target
            .take()
            .filter(|&index| self.queue.get(index).is_some_and(|t| t.same(track)))
            .or_else(|| self.queue.iter().position(|t| t.same(track)))
    }

    pub(in crate::tui) fn show_queue(&mut self) -> StoreResult<()> {
        self.show_listen()?;
        let current = self.current;
        if let Page::Listen(browser) = self.page_mut() {
            browser.show_queue(current);
            self.invalidate_frame();
        }
        Ok(())
    }

    pub(in crate::tui) fn enqueue_selection(&mut self) -> StoreResult<()> {
        let track = match &self.current().content {
            Page::Listen(browser) => browser.selected_track(&self.messages)?,
            _ => None,
        };
        if let Some(track) = track {
            let label = track.label();
            self.queue.push(track);
            self.sync_queue();
            let text = self
                .messages
                .format("queue-added", &[("track", &label)])
                .into_owned();
            self.notify(text);
        }
        Ok(())
    }

    pub(in crate::tui) fn dequeue_selection(&mut self) {
        let index = match &self.current().content {
            Page::Listen(browser) => browser.selected_queued(),
            _ => None,
        };
        let Some(index) = index.filter(|&i| i < self.queue.len()) else {
            return;
        };
        let track = self.queue.remove(index);
        self.current = match self.current {
            Some(current) if current == index => None,
            Some(current) if current > index => Some(current - 1),
            other => other,
        };
        self.sync_queue();
        let text = self
            .messages
            .format("queue-removed", &[("track", &track.label())])
            .into_owned();
        self.notify(text);
    }

    /// Gives every recordings page the queue as it stands now.
    pub(super) fn sync_queue(&mut self) {
        let queue = &self.queue;
        for layer in &mut self.pages {
            if let Page::Listen(browser) = &mut layer.content {
                browser.set_queue(queue);
            }
        }
        if let Some(browser) = &mut self.starting {
            browser.set_queue(queue);
        }
        if let Some(download) = &mut self.download {
            download.browser.set_queue(queue);
        }
        self.invalidate_frame();
    }

    pub(in crate::tui) fn cycle_repeat(&mut self) {
        let repeat = self.repeat.next();
        self.repeat = repeat;
        if let Some(player) = &mut self.playback {
            if let Err(error) = player.set_loop(repeat == crate::tui::queue::Repeat::Surah) {
                self.notify(error.to_string());
                return;
            }
        }
        self.remember(|p| p.repeat = Some(repeat));
        let value = self.messages.text(repeat.key()).into_owned();
        let text = self
            .messages
            .format("repeat-changed", &[("repeat", &value)])
            .into_owned();
        self.notify(text);
    }

    /// The settings row goes round the speeds.
    pub(super) fn cycle_speed(&mut self) {
        if step_speed(self.speed, true).is_some() {
            self.change_speed(true);
        } else {
            self.set_speed(SPEEDS[0]);
        }
    }

    pub(in crate::tui) fn change_speed(&mut self, faster: bool) {
        let Some(speed) = step_speed(self.speed, faster) else {
            let edge = if faster {
                "speed-fastest"
            } else {
                "speed-slowest"
            };
            self.notify(self.messages.text(edge).into_owned());
            return;
        };
        self.set_speed(speed);
    }

    fn set_speed(&mut self, speed: f64) {
        if let Some(player) = &mut self.playback {
            if let Err(error) = player.set_speed(speed) {
                self.notify(error.to_string());
                return;
            }
        }
        self.speed = speed;
        self.remember(|p| p.speed = Some(speed));
        let label = speed_label(speed, "×");
        let text = self
            .messages
            .format("speed-changed", &[("speed", &label)])
            .into_owned();
        self.notify(text);
    }
}
