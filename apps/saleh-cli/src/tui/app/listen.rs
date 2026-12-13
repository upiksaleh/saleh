use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::Layer;
use crate::tui::sections::{
    Page,
    listen::{Browser, Outcome},
};

use super::App;

pub(super) struct BackgroundDownload {
    pub(super) browser: Browser,
    failure: Option<String>,
}

impl App {
    pub(super) fn listen_ticking(&self) -> bool {
        self.busy()
            || self.starting.is_some()
            || self
                .download
                .as_ref()
                .is_some_and(|download| download.browser.busy())
    }

    pub(super) fn tick_listen(&mut self) {
        if let Some(Layer {
            content: Page::Listen(browser),
            ..
        }) = self.pages.last_mut()
        {
            let was_busy = browser.busy();
            let outcome = browser.poll(&self.messages);
            if was_busy && !browser.busy() {
                self.invalidate_frame();
            }
            match outcome {
                Ok(outcome) => self.listen_outcome(outcome),
                Err(error) => {
                    self.error(error);
                }
            }
        }
        if let Some(browser) = &mut self.starting {
            match browser.poll(&self.messages) {
                Ok(Outcome::Stay) => (),
                Ok(Outcome::Failed(message, recovery)) => {
                    let browser = self.starting.take().expect("checked above");
                    let failed = self.queue_target.take().filter(|_| self.skip_failed);
                    if failed.is_some_and(|index| self.skip_failed_track(index, &message)) {
                        return;
                    }
                    // Reopen the recordings so another one can be chosen.
                    self.pages.push(Layer::new(Page::Listen(browser)));
                    self.invalidate_frame();
                    self.text_dialog("error", message, recovery);
                }
                Ok(outcome) => {
                    self.starting = None;
                    self.background_outcome(outcome);
                }
                Err(error) => {
                    self.starting = None;
                    self.error(error);
                }
            }
        }
        if let Some(download) = &mut self.download {
            match download.browser.poll(&self.messages) {
                Ok(Outcome::Notify(message)) => self.notify(message),
                Ok(Outcome::Failed(error, _)) => self.background_download_failed(error),
                Err(error) => self.background_download_failed(error.to_string()),
                _ => (),
            }
        }
    }

    fn background_download_failed(&mut self, error: String) {
        if let Some(download) = &mut self.download {
            download.failure = Some(error);
        }
        self.notify(self.messages.text("download-failed").into_owned());
    }

    fn background_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Playing(player, track) => {
                self.start_playback(player, *track);
                self.invalidate_frame();
            }
            Outcome::Queue(tracks, start, note) => self.load_queue(tracks, start, note),
            Outcome::Notify(message) => self.notify(message),
            Outcome::Stay | Outcome::Close | Outcome::Failed(..) => (),
        }
    }

    /// Returns to the previous page while a recording starts, so keys pressed during the wait
    /// reach that page instead of the recordings it is leaving.
    pub(super) fn detach_starting_playback(&mut self) {
        let starting = matches!(
            &self.current().content,
            Page::Listen(browser) if browser.starting_playback()
        );
        if starting && self.pages.len() > 1 {
            if let Some(Layer {
                content: Page::Listen(browser),
                ..
            }) = self.pages.pop()
            {
                self.skip_failed = false;
                self.starting = Some(browser);
                self.invalidate_frame();
            }
        }
    }

    fn listen_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Stay => (),
            Outcome::Close => {
                self.pages.pop();
                self.invalidate_frame();
            }
            Outcome::Playing(player, track) => {
                self.pages.pop();
                self.start_playback(player, *track);
                self.invalidate_frame();
            }
            Outcome::Queue(tracks, start, note) => {
                self.pages.pop();
                self.load_queue(tracks, start, note);
            }
            Outcome::Notify(message) => self.notify(message),
            Outcome::Failed(message, recovery) => self.text_dialog("error", message, recovery),
        }
    }

    pub(in crate::tui) fn browser_action(&mut self, action: CommandId) -> StoreResult<()> {
        if let Some(Layer {
            content: Page::Listen(browser),
            ..
        }) = self.pages.last_mut()
        {
            if matches!(action, CommandId::OpenSelection | CommandId::Restart) {
                self.queue_target = browser.selected_queued();
            }
            let outcome = browser.activate(action, &self.messages, &mut self.playback)?;
            self.invalidate_frame();
            self.listen_outcome(outcome);
            self.detach_starting_playback();
        }
        Ok(())
    }

    pub(in crate::tui) fn show_local_recordings(&mut self) {
        if let Page::Listen(browser) = self.page_mut() {
            browser.show_local();
            self.invalidate_frame();
        }
    }

    pub(in crate::tui) fn show_listen(&mut self) -> StoreResult<()> {
        if matches!(&self.current().content, Page::Listen(_)) {
            return Ok(());
        }
        if let Some(download) = self.download.take() {
            self.pages.push(Layer::new(Page::Listen(download.browser)));
            self.invalidate_frame();
            if let Some(error) = download.failure {
                self.text_dialog("error", error, Some(CommandId::Download));
            }
            return Ok(());
        }
        let preferred = self.pages.iter().rev().find_map(|p| match &p.content {
            Page::Home(home) => home.selected(),
            Page::Reading(reading) => Some(reading.surah),
            _ => None,
        });
        let mut browser = Browser::new(&self.profile, self.language, self.offline, preferred)?;
        browser.set_queue(&self.queue);
        self.pages.push(Layer::new(Page::Listen(browser)));
        self.invalidate_frame();
        Ok(())
    }

    pub(super) fn busy(&self) -> bool {
        matches!(&self.current().content, Page::Listen(browser) if browser.busy())
    }

    pub(super) fn back_from_listen(&mut self) -> StoreResult<()> {
        if matches!(&self.current().content, Page::Listen(browser) if browser.downloading()) {
            if let Some(Layer {
                content: Page::Listen(browser),
                ..
            }) = self.pages.pop()
            {
                self.download = Some(BackgroundDownload {
                    browser,
                    failure: None,
                });
                self.invalidate_frame();
            }
        } else {
            self.browser_action(CommandId::Back)?;
        }
        Ok(())
    }
}
