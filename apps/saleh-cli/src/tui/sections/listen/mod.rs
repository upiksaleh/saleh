mod collection;
mod keep;
mod screen;
mod shelf;
mod view;

pub(in crate::tui) use keep::{Removing, Saving};

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use saleh_reader::SurahId;
use saleh_recitation::{Recitation, Reciter};

use crate::audio_library::{AudioLibrary, PlaybackRecord, RevisionChanged};
use crate::catalogs::{self, Catalogs, Opened};
use crate::playback::{BackendUnavailable, Playback};
use crate::profile::StoreResult;
use crate::tui::commands::{CommandId, ListenContext, ListenPanel};
use crate::tui::hit::{Focus, Layer, RowId};
use crate::tui::messages::{Language, Messages};
use crate::tui::player::stop;
use crate::tui::queue::{Source, Track};
use crate::tui::surahs;
use crate::tui::ui::list::Choices;
use crate::{catalog, download};

use screen::Screen;
use shelf::{CatalogItem, CatalogRow, Shelf, catalog_rows, surah_rows};

pub(in crate::tui) struct Browser {
    profile: PathBuf,
    language: Language,
    pub offline: bool,
    preferred: Option<SurahId>,
    screens: Vec<Layer<Screen>>,
    pending: Option<Pending>,
    pub status: Option<String>,
    /// The surah and reciter that the player holds, to mark their row.
    pub now_playing: Option<(SurahId, String)>,
    /// The play queue, which the application keeps.
    queue: Vec<Track>,
    /// The queue position of the playing track.
    pub playing_queued: Option<usize>,
}

struct Pending {
    events: Receiver<Event>,
    label: String,
    action: CommandId,
}

enum Response {
    Reciters(Vec<Reciter>),
    Sets(Vec<Recitation>),
    Installed(i64),
    Playing(Box<Playback>, Box<Track>),
    Catalog(Box<Opened>),
    Queue(Box<collection::Built>, String),
}

enum Event {
    Progress(u64, Option<u64>),
    Done(Result<Response, Failure>),
}

enum Failure {
    RevisionChanged,
    BackendUnavailable,
    Other(String),
}

pub(in crate::tui) enum Outcome {
    Stay,
    Close,
    Playing(Box<Playback>, Box<Track>),
    /// A new play queue, the position to start at, and a note on what it holds.
    Queue(Vec<Track>, usize, String),
    Notify(String),
    Failed(String, Option<CommandId>),
}

impl Browser {
    pub fn new(
        profile: &Path,
        language: Language,
        offline: bool,
        preferred: Option<SurahId>,
    ) -> StoreResult<Self> {
        let rows = AudioLibrary::local_entries(profile)?;
        let index = rows
            .iter()
            .position(|r| Some(r.surah) == preferred && r.active)
            .or_else(|| rows.iter().position(|r| Some(r.surah) == preferred));
        Ok(Self {
            profile: profile.into(),
            language,
            offline,
            preferred,
            screens: vec![Layer::new(Screen::Installed(Choices::new(rows, index)))],
            pending: None,
            status: None,
            now_playing: None,
            queue: Vec::new(),
            playing_queued: None,
        })
    }

    fn screen(&self) -> &Screen {
        &self
            .screens
            .last()
            .expect("recording list stays open")
            .content
    }

    fn screen_mut(&mut self) -> &mut Screen {
        &mut self
            .screens
            .last_mut()
            .expect("recording list stays open")
            .content
    }

    pub fn selected_row(&self) -> Option<RowId> {
        self.screen().selected_row()
    }

    pub fn focus(&self) -> Option<Focus> {
        self.screens.last().and_then(|screen| screen.focus)
    }

    pub fn set_focus(&mut self, focus: Focus) {
        self.screens
            .last_mut()
            .expect("recording list stays open")
            .focus = Some(focus);
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Leaves the catalog for the recordings in the profile.
    pub fn show_local(&mut self) {
        if !self.busy() {
            self.screens.truncate(1);
        }
    }

    /// Shows the play queue in place of the catalog.
    pub fn show_queue(&mut self, current: Option<usize>) {
        if !self.busy() {
            self.screens.truncate(1);
            self.push(Screen::Queue(Choices::new(self.queue.clone(), current)));
        }
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    /// Takes the queue after it changed, keeping the cursor near where it was.
    pub fn set_queue(&mut self, tracks: &[Track]) {
        self.queue = tracks.to_vec();
        for layer in &mut self.screens {
            if let Screen::Queue(choices) = &mut layer.content {
                let index = choices
                    .cursor
                    .selected()
                    .map(|i| i.min(tracks.len().saturating_sub(1)))
                    .filter(|_| !tracks.is_empty());
                *choices = Choices::new(tracks.to_vec(), index);
            }
        }
    }

    /// The position in the queue of the selected track on the queue tab.
    pub fn selected_queued(&self) -> Option<usize> {
        match self.screen() {
            Screen::Queue(choices) => choices.cursor.selected(),
            _ => None,
        }
    }

    pub fn command_context(&self) -> ListenContext {
        let screen = self.screen();
        let panel = match screen {
            Screen::Installed(_) => ListenPanel::Local,
            Screen::Search(_) => ListenPanel::Search,
            Screen::Reciters(_)
            | Screen::Sets(_)
            | Screen::Catalogs(_)
            | Screen::Sections { .. }
            | Screen::Entries { .. }
            | Screen::Collection { .. }
            | Screen::Tracks { .. } => ListenPanel::Catalog,
            Screen::Surahs { .. } => ListenPanel::CatalogSurahs,
            Screen::Queue(_) => ListenPanel::Queue,
        };
        ListenContext {
            panel,
            selected: screen.has_selection(),
            busy: self.busy(),
            playable: self.playable(),
            keep: self.keep(),
            listable: self.listable(),
        }
    }

    pub fn downloading(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.action == CommandId::Download)
    }

    /// Whether the pending request starts playback rather than browsing or downloading.
    pub fn starting_playback(&self) -> bool {
        !self.downloading() && self.audio_progress().is_some()
    }

    pub fn pending_label(&self) -> Option<&str> {
        self.pending.as_ref().map(|p| p.label.as_str())
    }

    pub fn audio_progress(&self) -> Option<(&str, &str)> {
        let pending = self.pending.as_ref()?;
        let audio = match pending.action {
            CommandId::Download | CommandId::Restart | CommandId::Resume => true,
            CommandId::OpenSelection => {
                matches!(
                    self.screen(),
                    Screen::Installed(_)
                        | Screen::Surahs { .. }
                        | Screen::Queue(_)
                        | Screen::Entries { .. }
                        | Screen::Tracks { .. }
                )
            }
            _ => false,
        };
        audio.then_some((self.status.as_deref()?, pending.label.as_str()))
    }

    pub fn resume(&mut self, saved: PlaybackRecord, messages: &Messages) {
        if self.busy() {
            return;
        }
        let profile = self.profile.clone();
        let language = self.language;
        let offline = self.offline;
        let label = format!("{} · {}", surahs::name(saved.surah), saved.reciter);
        let unavailable = messages.text("audio-saved-unavailable").into_owned();
        let track = Track {
            surah: saved.surah,
            reciter: saved.reciter.clone(),
            source: Source::Saved(saved.clone()),
        };
        self.start(
            CommandId::Resume,
            label,
            messages.text("audio-loading").into_owned(),
            move |_| {
                let player = if let Some(player) = Playback::resume_local(&profile, &saved)? {
                    player
                } else if saved.streaming && !offline {
                    let recording =
                        catalog::online(offline, language)?.resolve(&saved.item, saved.surah)?;
                    if recording.sha256.as_deref() != Some(&saved.digest) {
                        return Err(RevisionChanged.into());
                    }
                    Playback::stream(&profile, recording, false, None)?
                } else {
                    return Err(unavailable.into());
                };
                Ok(Response::Playing(Box::new(player), Box::new(track)))
            },
        );
    }

    fn start(
        &mut self,
        action: CommandId,
        label: String,
        status: String,
        task: impl FnOnce(&Sender<Event>) -> StoreResult<Response> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(Pending {
            events: rx,
            label,
            action,
        });
        self.status = Some(status);
        std::thread::spawn(move || {
            let result = task(&tx).map_err(|e| {
                if e.is::<RevisionChanged>() {
                    Failure::RevisionChanged
                } else if e.is::<BackendUnavailable>() {
                    Failure::BackendUnavailable
                } else {
                    Failure::Other(e.to_string())
                }
            });
            let _ = tx.send(Event::Done(result));
        });
    }

    pub fn poll(&mut self, messages: &Messages) -> StoreResult<Outcome> {
        let Some(pending) = &self.pending else {
            return Ok(Outcome::Stay);
        };
        let result = loop {
            match pending.events.try_recv() {
                Ok(Event::Progress(bytes, total)) => {
                    let amount = match total {
                        Some(total) => format!("{bytes}/{total}"),
                        None => bytes.to_string(),
                    };
                    self.status = Some(
                        messages
                            .format("download-progress", &[("bytes", &amount)])
                            .into_owned(),
                    );
                }
                Ok(Event::Done(result)) => break result,
                Err(TryRecvError::Empty) => return Ok(Outcome::Stay),
                Err(TryRecvError::Disconnected) => {
                    break Err(Failure::Other(
                        messages.text("audio-interrupted").into_owned(),
                    ));
                }
            }
        };
        let action = pending.action;
        self.pending = None;
        self.status = None;
        match result {
            Ok(Response::Reciters(rows)) => self.push(Screen::Reciters(Choices::new(rows, None))),
            Ok(Response::Sets(rows)) => self.push(Screen::Sets(Choices::new(rows, None))),
            Ok(Response::Playing(player, track)) => return Ok(Outcome::Playing(player, track)),
            Ok(Response::Catalog(opened)) => return Ok(self.open_shelf(*opened, messages)),
            Ok(Response::Queue(built, title)) => {
                return Ok(queue_outcome(*built, &title, messages));
            }
            Ok(Response::Installed(id)) => {
                let rows = AudioLibrary::local_entries(&self.profile)?;
                let selected = rows.iter().position(|r| r.installation == Some(id));
                self.screens = vec![Layer::new(Screen::Installed(Choices::new(rows, selected)))];
                return Ok(Outcome::Notify(
                    messages.text("available-offline").into_owned(),
                ));
            }
            Err(Failure::RevisionChanged) => {
                if action == CommandId::Resume {
                    return Ok(Outcome::Failed(
                        messages.text("audio-saved-unavailable").into_owned(),
                        None,
                    ));
                }
                self.reload_changed_recording()?;
                return Ok(Outcome::Failed(
                    messages.text("audio-revision-changed").into_owned(),
                    Some(CommandId::Restart),
                ));
            }
            Err(Failure::BackendUnavailable) => {
                return Ok(Outcome::Failed(
                    messages.text("audio-need-player").into_owned(),
                    None,
                ));
            }
            Err(Failure::Other(message)) => {
                self.mark_failed();
                let retry = (action == CommandId::Download).then_some(CommandId::Download);
                return Ok(Outcome::Failed(message, retry));
            }
        }
        Ok(Outcome::Stay)
    }

    fn push(&mut self, screen: Screen) {
        self.screens.push(Layer::new(screen));
    }

    pub fn select_recording(&mut self, row: &RowId) -> bool {
        if self.busy() {
            return false;
        }
        self.screens.truncate(1);
        self.screen_mut().select(row)
    }

    pub fn open_local_reciter(&mut self, name: &str) -> StoreResult<()> {
        if !self.busy() {
            let rows: Vec<_> = AudioLibrary::local_entries(&self.profile)?
                .into_iter()
                .filter(|row| row.available && row.reciter == name)
                .collect();
            let preferred = rows
                .iter()
                .position(|row| Some(row.surah) == self.preferred);
            self.push(Screen::Installed(Choices::new(rows, preferred)));
        }
        Ok(())
    }

    pub fn select_catalog_reciter(&mut self, code: &str) -> bool {
        if self.offline || self.busy() {
            return false;
        }
        let Some(index) = self.screens.iter().rposition(|layer| {
            matches!(&layer.content, Screen::Reciters(rows) if rows.rows.iter().any(|row| row.code == code))
        }) else {
            return false;
        };
        self.screens.truncate(index + 1);
        self.screen_mut().select(&RowId::Reciter(code.to_owned()))
    }

    pub fn open_reciter_search(&mut self, query: String, messages: &Messages) -> bool {
        if self.offline || self.busy() {
            return false;
        }
        self.screens.truncate(1);
        if let Ok(rows) = catalog_rows(&self.profile, self.offline, messages) {
            let search = rows.len() - 1;
            self.push(Screen::Catalogs(Choices::new(rows, Some(search))));
        }
        self.push(Screen::Search(query));
        true
    }

    /// Show what is inside a catalog that finished opening.
    fn open_shelf(&mut self, mut opened: Opened, messages: &Messages) -> Outcome {
        if opened.record.kind == crate::catalogs::store::Kind::Mine {
            opened.record.title = messages.text("my-catalog").into_owned();
        }
        let warning = opened.warning.is_some();
        if let Screen::Catalogs(rows) = self.screen_mut() {
            if let Some(CatalogRow::Catalog(item)) = rows
                .cursor
                .selected()
                .and_then(|index| rows.rows.get_mut(index))
            {
                *item = CatalogItem::new(&opened.record, catalogs::now());
                item.failed = warning;
            }
        }
        let shelf = Rc::new(Shelf {
            opened,
            language: self.language.code(),
        });
        match shelf.sections() {
            Some(sections) => self.push(Screen::Sections {
                shelf,
                choices: Choices::new(sections, None),
            }),
            None => {
                let entries = shelf.entries(None);
                self.push(Screen::Entries {
                    shelf,
                    choices: Choices::new(entries, None),
                });
            }
        }
        if warning {
            Outcome::Notify(messages.text("catalog-saved-copy").into_owned())
        } else {
            Outcome::Stay
        }
    }

    /// Mark the selected catalog when opening it failed.
    fn mark_failed(&mut self) {
        if let Screen::Catalogs(rows) = self.screen_mut() {
            if let Some(CatalogRow::Catalog(item)) = rows
                .cursor
                .selected()
                .and_then(|index| rows.rows.get_mut(index))
            {
                item.failed = true;
            }
        }
    }

    fn reload_changed_recording(&mut self) -> StoreResult<()> {
        let Screen::Installed(choices) = self.screen() else {
            return Ok(());
        };
        let Some(selected) = choices.selected() else {
            return Ok(());
        };
        let rows = AudioLibrary::local_entries(&self.profile)?;
        let index = rows
            .iter()
            .position(|r| r.surah == selected.surah && r.installation == selected.installation)
            .or_else(|| {
                rows.iter()
                    .position(|r| r.surah == selected.surah && r.active)
            });
        if index.is_some() {
            *self.screen_mut() = Screen::Installed(Choices::new(rows, index));
        }
        Ok(())
    }

    pub fn activate(
        &mut self,
        action: CommandId,
        messages: &Messages,
        playback: &mut Option<Box<Playback>>,
    ) -> StoreResult<Outcome> {
        if self.busy() {
            return Ok(Outcome::Stay);
        }
        self.status = None;
        if action == CommandId::Back {
            return if self.screens.len() > 1 {
                self.screens.pop();
                Ok(Outcome::Stay)
            } else {
                Ok(Outcome::Close)
            };
        }
        let offline = self.offline;
        let language = self.language;
        let preferred = self.preferred;
        let network = move || catalog::online(offline, language);
        let profile = self.profile.clone();
        let loading = || messages.text("audio-loading").into_owned();
        let label = self.screen().selection().unwrap_or_default();
        match (self.screen(), action) {
            (Screen::Installed(_) | Screen::Queue(_), CommandId::Catalog) => {
                self.screens.truncate(1);
                let rows = catalog_rows(&profile, offline, messages)?;
                self.push(Screen::Catalogs(Choices::new(rows, None)));
            }
            (Screen::Catalogs(rows), CommandId::OpenSelection) => match rows.selected() {
                Some(CatalogRow::Search) => {
                    if offline {
                        return Err(messages.text("audio-offline").into_owned().into());
                    }
                    self.push(Screen::Search(String::new()));
                }
                Some(CatalogRow::Catalog(item)) => {
                    let id = item.id.clone();
                    self.start(
                        action,
                        label,
                        messages.text("catalog-opening").into_owned(),
                        move |_| {
                            let catalogs = Catalogs::for_profile(&profile, offline)?;
                            let opened = catalogs.open_catalog(&id, false, catalogs::now())?;
                            Ok(Response::Catalog(Box::new(opened)))
                        },
                    );
                }
                None => (),
            },
            (Screen::Sections { shelf, choices }, CommandId::OpenSelection) => {
                if let Some(section) = choices.selected() {
                    let shelf = Rc::clone(shelf);
                    let entries = shelf.entries(Some(section.id.as_deref()));
                    self.push(Screen::Entries {
                        shelf,
                        choices: Choices::new(entries, None),
                    });
                }
            }
            (Screen::Entries { shelf, choices }, CommandId::OpenSelection) => {
                if let Some(row) = choices.selected() {
                    let shelf = Rc::clone(shelf);
                    let id = row.id.clone();
                    return self.open_entry(&shelf, &id, messages, playback);
                }
            }
            (
                Screen::Collection {
                    shelf,
                    entry,
                    choices,
                },
                CommandId::OpenSelection,
            ) => {
                let Some(from) = choices.cursor.selected() else {
                    return Ok(Outcome::Stay);
                };
                if offline {
                    return Err(messages.text("catalog-needs-network").into_owned().into());
                }
                let item = &choices.rows[from];
                if item.missing {
                    return Ok(Outcome::Failed(
                        messages
                            .format("collection-missing", &[("catalog", &item.catalog)])
                            .into_owned(),
                        None,
                    ));
                }
                let title = shelf
                    .entry(entry)
                    .map(|e| e.title(shelf.language))
                    .unwrap_or_else(|| entry.clone());
                let items = choices.rows.clone();
                let language = shelf.language;
                self.start(
                    action,
                    title.clone(),
                    messages.text("collection-preparing").into_owned(),
                    move |_| {
                        let built = collection::build(&profile, offline, language, &items, from)?;
                        Ok(Response::Queue(Box::new(built), title))
                    },
                );
            }
            (
                Screen::Tracks {
                    shelf,
                    entry,
                    choices,
                },
                CommandId::OpenSelection,
            ) => {
                if let Some(&surah) = choices.selected() {
                    let shelf = Rc::clone(shelf);
                    let entry = entry.clone();
                    let track = self.entry_track(&shelf, &entry, Some(surah), messages)?;
                    self.play(track, action, false, messages, playback)?;
                }
            }
            (
                Screen::Installed(_) | Screen::Queue(_),
                CommandId::OpenSelection | CommandId::Restart,
            ) => {
                if let Some(track) = self.selected_track(messages)? {
                    self.play(
                        track,
                        action,
                        action == CommandId::Restart,
                        messages,
                        playback,
                    )?;
                }
            }
            (Screen::Search(query), CommandId::OpenSelection) => {
                let query = query.trim().to_owned();
                self.start(action, query.clone(), loading(), move |_| {
                    Ok(Response::Reciters(
                        network()?.reciters((!query.is_empty()).then_some(query.as_str()))?,
                    ))
                });
            }
            (Screen::Reciters(choices), CommandId::OpenSelection) => {
                if let Some(reciter) = choices.selected() {
                    let code = reciter.code.clone();
                    self.start(action, label, loading(), move |_| {
                        Ok(Response::Sets(network()?.recitations(&code, None)?))
                    });
                }
            }
            (Screen::Sets(choices), CommandId::OpenSelection) => {
                if let Some(set) = choices.selected() {
                    let index = set.surahs.iter().position(|id| Some(*id) == preferred);
                    self.push(Screen::Surahs {
                        code: set.code.clone(),
                        reciter: set.reciter.name.clone(),
                        choices: Choices::new(set.surahs.clone(), index),
                    });
                }
            }
            (
                Screen::Surahs { code, choices, .. },
                CommandId::OpenSelection | CommandId::Restart | CommandId::Download,
            ) => {
                if let Some(&surah) = choices.selected() {
                    let code = code.clone();
                    let label = format!("{} · {code}", surahs::name(surah));
                    if action == CommandId::Download {
                        self.start(
                            action,
                            label,
                            messages.text("audio-downloading").into_owned(),
                            move |tx| {
                                let (id, _) = download::download(
                                    &profile,
                                    network()?,
                                    &code,
                                    surah,
                                    &mut |n, total| {
                                        let _ = tx.send(Event::Progress(n, total));
                                    },
                                )?;
                                Ok(Response::Installed(id))
                            },
                        );
                    } else if let Some(track) = self.selected_track(messages)? {
                        let from_start = action == CommandId::Restart;
                        self.play(track, action, from_start, messages, playback)?;
                    }
                }
            }
            _ => (),
        }
        Ok(Outcome::Stay)
    }

    /// Open an entry: its surahs, its single recording, or a note for the
    /// kinds that have nothing to play here.
    fn open_entry(
        &mut self,
        shelf: &Rc<Shelf>,
        id: &str,
        messages: &Messages,
        playback: &mut Option<Box<Playback>>,
    ) -> StoreResult<Outcome> {
        use saleh_catalog::Entry;
        let Some(entry) = shelf.entry(id) else {
            return Ok(Outcome::Stay);
        };
        match entry {
            Entry::Recitation(recitation) => {
                let surahs = surah_rows(entry);
                let index = surahs.iter().position(|id| Some(*id) == self.preferred);
                match &recitation.source {
                    Some(source) if source.provider == "mp3quran" => {
                        self.push(Screen::Surahs {
                            code: source.code.clone(),
                            reciter: recitation.reciter.name.get(shelf.language).to_owned(),
                            choices: Choices::new(surahs, index),
                        });
                    }
                    Some(source) => {
                        return Ok(Outcome::Failed(
                            messages
                                .format("catalog-provider", &[("provider", &source.provider)])
                                .into_owned(),
                            None,
                        ));
                    }
                    None => self.push(Screen::Tracks {
                        shelf: Rc::clone(shelf),
                        entry: id.to_owned(),
                        choices: Choices::new(surahs, index),
                    }),
                }
            }
            Entry::Recording(_) => {
                let track = self.entry_track(shelf, id, None, messages)?;
                self.play(track, CommandId::OpenSelection, false, messages, playback)?;
            }
            Entry::Collection(_) => {
                let items = collection::items(shelf, id, &self.profile);
                self.push(Screen::Collection {
                    shelf: Rc::clone(shelf),
                    entry: id.to_owned(),
                    choices: Choices::new(items, None),
                });
            }
            Entry::Edition(_) => {
                let root = &shelf.opened.loaded.catalog.root;
                let target = format!("{}/{id}", root.id);
                return Ok(Outcome::Notify(
                    messages
                        .format("catalog-edition", &[("target", &target)])
                        .into_owned(),
                ));
            }
            Entry::Verses(_) | Entry::Link(_) => {
                return Ok(Outcome::Notify(
                    messages.text("catalog-no-audio").into_owned(),
                ));
            }
        }
        Ok(Outcome::Stay)
    }

    /// The track for a direct media file of a catalog entry.
    fn entry_track(
        &self,
        shelf: &Shelf,
        id: &str,
        surah: Option<SurahId>,
        messages: &Messages,
    ) -> StoreResult<Track> {
        if self.offline {
            return Err(messages.text("catalog-needs-network").into_owned().into());
        }
        let catalog = &shelf.opened.loaded.catalog;
        let entry = catalog
            .entry(id)
            .ok_or("the entry is no longer in the catalog")?;
        if let Some(source) = entry_provider(entry).filter(|p| *p != "mp3quran") {
            return Err(messages
                .format("catalog-provider", &[("provider", source)])
                .into_owned()
                .into());
        }
        collection::track(catalog, entry, surah, shelf.language)
    }

    /// Whether the selection is a recording that can be played or added to the queue.
    pub(super) fn playable(&self) -> bool {
        match self.screen() {
            Screen::Installed(rows) => rows.selected().is_some_and(|r| r.available),
            Screen::Surahs { choices, .. } | Screen::Tracks { choices, .. } => {
                choices.selected().is_some()
            }
            Screen::Entries { choices, .. } => choices
                .selected()
                .is_some_and(|r| r.kind == "entry-recording"),
            Screen::Queue(choices) => choices.selected().is_some(),
            _ => false,
        }
    }

    /// The selected recording as a track for the queue.
    pub fn selected_track(&self, messages: &Messages) -> StoreResult<Option<Track>> {
        Ok(match self.screen() {
            Screen::Installed(rows) => rows.selected().map(|r| Track {
                surah: r.surah,
                reciter: r.reciter.clone(),
                source: Source::Local {
                    installation: r.installation,
                    digest: r.digest.clone(),
                },
            }),
            Screen::Surahs {
                code,
                reciter,
                choices,
            } => choices.selected().map(|&surah| Track {
                surah,
                reciter: reciter.clone(),
                source: Source::Mp3Quran(code.clone()),
            }),
            Screen::Tracks {
                shelf,
                entry,
                choices,
            } => match choices.selected() {
                Some(&surah) => Some(self.entry_track(shelf, entry, Some(surah), messages)?),
                None => None,
            },
            Screen::Entries { shelf, choices } => match choices.selected() {
                Some(row) if row.kind == "entry-recording" => {
                    Some(self.entry_track(shelf, &row.id, None, messages)?)
                }
                _ => None,
            },
            Screen::Queue(choices) => choices.selected().cloned(),
            _ => None,
        })
    }

    /// Opens `track` in the background; the outcome carries the player and the track.
    pub fn play(
        &mut self,
        track: Track,
        action: CommandId,
        from_start: bool,
        messages: &Messages,
        playback: &mut Option<Box<Playback>>,
    ) -> StoreResult<()> {
        let profile = self.profile.clone();
        let offline = self.offline;
        let language = self.language;
        stop(playback)?;
        self.start(
            action,
            track.label(),
            messages.text("audio-loading").into_owned(),
            move |_| {
                let player = track.open(&profile, offline, language, from_start)?;
                Ok(Response::Playing(Box::new(player), Box::new(track)))
            },
        );
        Ok(())
    }

    pub fn details(&self, messages: &Messages) -> Option<String> {
        screen::details(self.screen(), messages)
    }
}

/// The provider an entry streams from, if it names one.
fn entry_provider(entry: &saleh_catalog::Entry) -> Option<&str> {
    match entry {
        saleh_catalog::Entry::Recitation(e) => e.source.as_ref().map(|s| s.provider.as_str()),
        _ => None,
    }
}

/// The outcome of a collection's queue: play it, or say why nothing can play.
fn queue_outcome(built: collection::Built, title: &str, messages: &Messages) -> Outcome {
    let items = built
        .skipped
        .iter()
        .map(|(target, _)| target.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if built.tracks.is_empty() {
        let mut text = messages
            .format("collection-empty", &[("title", title), ("items", &items)])
            .into_owned();
        for (target, reason) in &built.skipped {
            let reason = reason.clone().unwrap_or_else(|| {
                let catalog = target.split('/').next().unwrap_or(target);
                messages
                    .format("collection-missing", &[("catalog", catalog)])
                    .into_owned()
            });
            text.push_str(&format!("\n{target}: {reason}"));
        }
        return Outcome::Failed(text, None);
    }
    let count = built.tracks.len().to_string();
    let note = if built.skipped.is_empty() {
        messages.format("collection-queued", &[("title", title), ("count", &count)])
    } else {
        let skipped = built.skipped.len().to_string();
        messages.format(
            "collection-queued-skipped",
            &[
                ("title", title),
                ("count", &count),
                ("skipped", &skipped),
                ("items", &items),
            ],
        )
    };
    Outcome::Queue(built.tracks, built.start, note.into_owned())
}
