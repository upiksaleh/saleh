mod actions;
mod dialogs;
mod input;
mod listen;
mod playback;
mod terminal;

use std::path::PathBuf;

use crate::bookmarks::Bookmarks;
use crate::editions::Library;
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::commands::Keymap;
use super::hit::{Focus, FrameMap, Layer, Pointer};
use super::messages::{Language, Messages};
use super::player::PlayerView;
use super::sections::{Page, quran::Home};
use super::ui::dialog::Dialog;

use listen::BackgroundDownload;
pub(crate) use terminal::run;

pub(super) enum Effect {
    None,
    Copy(String),
    Quit,
}

pub(super) struct View<'a> {
    pub page: &'a mut Page,
    pub dialog: Option<&'a mut Dialog>,
    pub focus: Option<Focus>,
    pub preferred: Option<Focus>,
    pub messages: &'a Messages,
    pub notice: Option<&'a str>,
    pub offline: bool,
    pub free_reading: bool,
    pub player: Option<PlayerView>,
}

pub(super) struct App {
    profile: PathBuf,
    language: Language,
    offline: bool,
    library: Library,
    bookmarks: Bookmarks,
    pages: Vec<Layer<Page>>,
    dialogs: Vec<Layer<Dialog>>,
    download: Option<BackgroundDownload>,
    messages: Messages,
    keymap: Keymap,
    notice: Option<String>,
    playback: Option<Box<Playback>>,
    session: u64,
    seek_info: SeekInfo,
    map: FrameMap,
    pointer: Pointer,
}

impl App {
    pub(super) fn new(profile: PathBuf, language: Language, offline: bool) -> StoreResult<Self> {
        let bookmarks = Bookmarks::new(&profile);
        let library = Library::new(profile.clone());
        let home = Home::load(&library)?;
        let (keymap, warning) = Keymap::load(&profile);
        if let Some(warning) = warning {
            eprintln!("{warning}");
        }
        Ok(Self {
            profile,
            language,
            offline,
            library,
            bookmarks,
            pages: vec![Layer::new(Page::Home(home))],
            dialogs: Vec::new(),
            download: None,
            messages: Messages::new(language),
            keymap,
            notice: None,
            playback: None,
            session: 0,
            seek_info: SeekInfo::default(),
            map: FrameMap::default(),
            pointer: Pointer::default(),
        })
    }

    pub(super) fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    fn current(&self) -> &Layer<Page> {
        self.pages.last().expect("the library page stays open")
    }

    fn page_mut(&mut self) -> &mut Page {
        &mut self
            .pages
            .last_mut()
            .expect("the library page stays open")
            .content
    }

    fn requested_focus(&self) -> Option<Focus> {
        if let Some(dialog) = self.dialogs.last() {
            dialog.focus
        } else if let Page::Listen(browser) = &self.current().content {
            browser.focus()
        } else {
            self.current().focus
        }
    }

    fn preferred_focus(&self) -> Option<Focus> {
        match self.dialogs.last() {
            Some(dialog) => dialog.content.preferred_focus(),
            None => Some(self.current().content.section().preferred_focus()),
        }
    }

    fn focus(&self) -> Option<Focus> {
        let requested = self.requested_focus();
        let preferred = self.preferred_focus();
        if self.map.area.is_empty() {
            requested.or(preferred)
        } else {
            self.map.focus(requested, preferred)
        }
    }

    fn set_focus(&mut self, focus: Focus) {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.focus = Some(focus);
        } else if let Page::Listen(browser) = self.page_mut() {
            browser.set_focus(focus);
        } else {
            self.pages
                .last_mut()
                .expect("the library page stays open")
                .focus = Some(focus);
        }
    }

    pub(super) fn view(&mut self) -> View<'_> {
        let focus = self.requested_focus();
        let preferred = self.preferred_focus();
        let free_reading = self.current().content.free_reading();
        let player = self.player_view();
        View {
            page: &mut self
                .pages
                .last_mut()
                .expect("the library page stays open")
                .content,
            dialog: self.dialogs.last_mut().map(|d| &mut d.content),
            focus,
            preferred,
            messages: &self.messages,
            notice: self
                .notice
                .as_deref()
                .or_else(|| self.download.as_ref()?.browser.status.as_deref()),
            offline: self.offline,
            free_reading,
            player,
        }
    }

    pub(super) fn set_frame(&mut self, map: FrameMap) {
        self.pointer.redraw(&self.map, &map);
        self.map = map;
    }

    pub(super) fn frame_size(&self) -> (u16, u16) {
        (self.map.area.width, self.map.area.height)
    }

    pub(super) fn invalidate_frame(&mut self) {
        self.map = FrameMap::default();
        self.pointer.cancel();
    }

    pub(super) fn ticking(&self) -> bool {
        self.playback.is_some() || self.listen_ticking()
    }

    pub(super) fn tick(&mut self) {
        self.tick_playback();
        self.tick_listen();
    }
}
