mod actions;
mod dialogs;
mod input;
mod listen;
mod menus;
mod palette;
mod playback;
mod terminal;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use saleh_reader::VerseRef;

use crate::audio_library::{AudioLibrary, PlaybackRecord};
use crate::bookmarks::Bookmarks;
use crate::editions::Library;
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::commands::{CommandContext, Keymap};
use super::hit::{Focus, FrameMap, Layer, Pointer};
use super::messages::{Language, Messages};
use super::player::PlayerView;
use super::sections::{Page, listen::Browser, quran::Home};
use super::theme::Theme;
use super::ui::{dialog::Dialog, menu::Menu, toast::Toast};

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
    pub menu: Option<&'a mut Menu>,
    pub focus: Option<Focus>,
    pub preferred: Option<Focus>,
    pub messages: &'a Messages,
    pub toast: Option<&'a str>,
    pub offline: bool,
    pub player: Option<PlayerView>,
    pub last_playback: Option<&'a PlaybackRecord>,
    pub last_position: Option<Duration>,
    pub background_progress: Option<(&'a str, &'a str)>,
    pub context: CommandContext,
    pub keymap: &'a Keymap,
}

pub(super) struct App {
    profile: PathBuf,
    language: Language,
    offline: bool,
    library: Library,
    bookmarks: Bookmarks,
    pages: Vec<Layer<Page>>,
    dialogs: Vec<Layer<Dialog>>,
    menu: Option<Menu>,
    download: Option<BackgroundDownload>,
    starting: Option<Browser>,
    messages: Messages,
    keymap: Keymap,
    theme: Theme,
    toast: Option<Toast>,
    playback: Option<Box<Playback>>,
    last_playback: Option<PlaybackRecord>,
    last_position: Option<Duration>,
    ayah_marks: Option<Vec<u32>>,
    last_reading: Option<VerseRef>,
    session: u64,
    seek_info: SeekInfo,
    map: FrameMap,
    pointer: Pointer,
}

impl App {
    pub(super) fn new(profile: PathBuf, language: Language, offline: bool) -> StoreResult<Self> {
        let bookmarks = Bookmarks::new(&profile);
        let library = Library::new(profile.clone());
        let home = Home::load(&library, &profile)?;
        let (keymap, warning) = Keymap::load(&profile);
        if let Some(warning) = warning {
            eprintln!("{warning}");
        }
        let last_playback = AudioLibrary::last_playback(&profile).unwrap_or_default();
        let last_position = last_position(&profile, last_playback.as_ref());
        Ok(Self {
            profile,
            language,
            offline,
            library,
            bookmarks,
            pages: vec![Layer::new(Page::Home(home))],
            dialogs: Vec::new(),
            menu: None,
            download: None,
            starting: None,
            messages: Messages::new(language),
            keymap,
            theme: Theme::default(),
            toast: None,
            playback: None,
            last_playback,
            last_position,
            ayah_marks: None,
            last_reading: None,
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

    pub(super) fn view(&mut self, supported: bool) -> View<'_> {
        let focus = self.requested_focus();
        let preferred = self.preferred_focus();
        let player = self.player_view();
        let context = self.context_for(supported);
        View {
            page: &mut self
                .pages
                .last_mut()
                .expect("the library page stays open")
                .content,
            dialog: self.dialogs.last_mut().map(|d| &mut d.content),
            menu: self.menu.as_mut(),
            focus,
            preferred,
            messages: &self.messages,
            toast: self.toast.as_ref().map(|toast| toast.text.as_str()),
            offline: self.offline,
            player,
            last_playback: self.last_playback.as_ref(),
            last_position: self.last_position,
            background_progress: self
                .starting
                .as_ref()
                .and_then(Browser::audio_progress)
                .or_else(|| {
                    self.download
                        .as_ref()
                        .and_then(|d| d.browser.audio_progress())
                }),
            context,
            keymap: &self.keymap,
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

    fn notify(&mut self, text: String) {
        self.toast = Some(Toast::new(text, Instant::now()));
    }

    pub(super) fn expire_toast(&mut self, now: Instant) -> bool {
        if self.toast.as_ref().is_some_and(|toast| toast.expired(now)) {
            self.toast = None;
            return true;
        }
        false
    }

    pub(super) fn tick(&mut self) {
        self.tick_playback();
        self.tick_listen();
    }
}

fn last_position(profile: &std::path::Path, record: Option<&PlaybackRecord>) -> Option<Duration> {
    record.and_then(|record| AudioLibrary::saved_position(profile, record).ok().flatten())
}
