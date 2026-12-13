mod actions;
mod dialogs;
mod input;
mod listen;
mod menus;
mod mine;
mod palette;
mod playback;
mod queue;
mod reading;
mod settings;
mod terminal;

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use saleh_reader::{SurahId, VerseRef};

use crate::audio_library::{AudioLibrary, PlaybackRecord};
use crate::bookmarks::{Bookmark, Bookmarks};
use crate::editions::Library;
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::commands::{CommandContext, Keymap};
use super::hit::{Focus, FrameMap, Layer, Pointer};
use super::messages::{Language, Messages};
use super::player::PlayerView;
use super::preferences::{PreferenceFile, Preferences};
use super::queue::{Repeat, Track};
use super::sections::{
    Page,
    listen::Browser,
    quran::{Home, Resume, TextMode},
};
use super::theme::{Builtin, Theme};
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
    /// Why `keys.toml` could not be used, shown on the settings page.
    keymap_problem: Option<String>,
    preference_file: PreferenceFile,
    /// The choices saved in the profile; changing one rewrites the file.
    preferences: Preferences,
    theme: Theme,
    /// Draws plain ASCII symbols in place of the Unicode icons.
    pub(super) ascii_icons: bool,
    toast: Option<Toast>,
    playback: Option<Box<Playback>>,
    /// Tracks to play next, in order, and where the playing track stands in them.
    queue: Vec<Track>,
    current: Option<usize>,
    /// The queue position that a starting track came from.
    queue_target: Option<usize>,
    /// The starting track came from the queue, so a failure moves on to the next one.
    skip_failed: bool,
    repeat: Repeat,
    speed: f64,
    last_playback: Option<PlaybackRecord>,
    last_position: Option<Duration>,
    ayah_marks: Option<Vec<u32>>,
    last_reading: Option<VerseRef>,
    /// The open verse, saved as the last reading position once it settles.
    pending_read: Option<PendingRead>,
    saved_read: Option<(u8, u16)>,
    /// The text view and navigator the next reading page opens with.
    text_mode: TextMode,
    navigator: bool,
    #[cfg(test)]
    test_recitation: Option<(SurahId, u16)>,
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
        let (keymap, keymap_problem) = Keymap::load(&profile);
        if let Some(warning) = &keymap_problem {
            eprintln!("{warning}");
        }
        let (preference_file, preferences) = PreferenceFile::load(&profile);
        if let Some(problem) = preference_file.problem() {
            eprintln!("{problem}. Using default settings.");
        }
        let last_playback = AudioLibrary::last_playback(&profile).unwrap_or_default();
        let last_position = last_position(&profile, last_playback.as_ref());
        Ok(Self {
            profile,
            language,
            offline,
            library,
            bookmarks,
            pages: vec![Layer::new(Page::Home(Box::new(home)))],
            dialogs: Vec::new(),
            menu: None,
            download: None,
            starting: None,
            messages: Messages::new(language),
            keymap,
            keymap_problem,
            theme: preferences
                .theme
                .map_or_else(Theme::default, Builtin::theme),
            ascii_icons: preferences.ascii_icons.unwrap_or(false),
            toast: None,
            playback: None,
            queue: Vec::new(),
            current: None,
            queue_target: None,
            skip_failed: false,
            repeat: preferences.repeat.unwrap_or_default(),
            speed: preferences.speed.unwrap_or(1.0),
            last_playback,
            last_position,
            ayah_marks: None,
            last_reading: None,
            pending_read: None,
            saved_read: None,
            text_mode: preferences.text_mode.unwrap_or_default(),
            navigator: preferences.navigator.unwrap_or(true),
            preference_file,
            preferences,
            #[cfg(test)]
            test_recitation: None,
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
        let recited = self.recited_ayah();
        if let Page::Reading(reading) = self.page_mut() {
            reading.recited = recited
                .filter(|(surah, _)| *surah == reading.surah)
                .map(|(_, ayah)| ayah);
        }
        let playing = self
            .playback
            .as_ref()
            .map(|playback| (playback.surah, playback.reciter.clone()));
        let current = self.current.filter(|_| self.playback.is_some());
        if let Page::Listen(browser) = self.page_mut() {
            browser.now_playing = playing;
            browser.playing_queued = current;
        }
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

    /// Saves the open verse as the last reading position after it stays put
    /// for a moment, when the reader closes, and on exit (`force`). Returns
    /// whether the library's resume card changed.
    pub(super) fn save_reading_position(&mut self, now: Instant, force: bool) -> bool {
        let reading = self
            .pages
            .iter()
            .rev()
            .find_map(|layer| match &layer.content {
                Page::Reading(reading) => Some(reading),
                _ => None,
            });
        if let Some(reading) = reading {
            let key = (reading.surah.number(), reading.ayah);
            if self.saved_read == Some(key) {
                self.pending_read = None;
                return false;
            }
            if self
                .pending_read
                .as_ref()
                .is_none_or(|read| read.key != key)
            {
                self.pending_read = Some(PendingRead {
                    key,
                    verse: Bookmark::cite(
                        reading.verse().reference(),
                        &reading.arabic,
                        reading.translation.as_ref(),
                    ),
                    since: now,
                });
            }
            let settled = self
                .pending_read
                .as_ref()
                .is_some_and(|read| now.duration_since(read.since) >= READING_SAVE_DELAY);
            if !force && !settled {
                return false;
            }
        }
        let Some(read) = self.pending_read.take() else {
            return false;
        };
        let read_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        if self.bookmarks.save_last_read(&read.verse, read_at).is_err() {
            return false;
        }
        self.saved_read = Some(read.key);
        let resume = SurahId::try_from(u16::from(read.key.0))
            .ok()
            .map(|surah| Resume {
                surah,
                ayah: read.key.1,
                read_at,
            });
        if let Some(Layer {
            content: Page::Home(home),
            ..
        }) = self.pages.first_mut()
        {
            home.set_resume(resume);
        }
        true
    }

    #[cfg(test)]
    pub(super) fn set_clock(&mut self, now: chrono::DateTime<chrono::FixedOffset>) {
        if let Some(Layer {
            content: Page::Home(home),
            ..
        }) = self.pages.first_mut()
        {
            home.set_clock(now);
        }
    }

    pub(super) fn tick(&mut self) {
        self.tick_playback();
        self.tick_listen();
    }
}

/// How long a verse stays open before it becomes the last reading position.
const READING_SAVE_DELAY: Duration = Duration::from_secs(2);

struct PendingRead {
    key: (u8, u16),
    verse: Bookmark,
    since: Instant,
}

fn last_position(profile: &std::path::Path, record: Option<&PlaybackRecord>) -> Option<Duration> {
    record.and_then(|record| AudioLibrary::saved_position(profile, record).ok().flatten())
}
