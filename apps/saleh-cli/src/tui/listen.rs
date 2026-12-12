use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use crossterm::event::KeyCode;
use saleh_reader::SurahId;
use saleh_recitation::{Recitation, Reciter};

use super::interaction::{Action, Focus, Layer, ListCursor, RowId};
use super::messages::{Language, Messages};
use super::surahs;
use crate::audio_library::{AudioLibrary, RecordingEntry, RevisionChanged};
use crate::playback::{BackendUnavailable, Playback};
use crate::profile::StoreResult;
use crate::{catalog, download};

pub(super) struct Choices<T> {
    pub rows: Vec<T>,
    pub cursor: ListCursor,
}

impl<T> Choices<T> {
    pub fn new(rows: Vec<T>, selected: Option<usize>) -> Self {
        let selected = selected.or_else(|| (!rows.is_empty()).then_some(0));
        Self {
            rows,
            cursor: ListCursor::new(selected),
        }
    }

    pub fn selected(&self) -> Option<&T> {
        self.cursor.selected().and_then(|i| self.rows.get(i))
    }

    pub fn select(&mut self, matches: impl FnMut(&T) -> bool) -> bool {
        let Some(index) = self.rows.iter().position(matches) else {
            return false;
        };
        self.cursor.select(Some(index));
        true
    }

    pub fn navigate(&mut self, key: KeyCode) {
        self.cursor.navigate(self.rows.len(), key);
    }

    pub fn scroll(&mut self, delta: isize) {
        self.cursor.scroll(self.rows.len(), delta);
    }
}

pub(super) enum Screen {
    Installed(Choices<RecordingEntry>),
    Search(String),
    Reciters(Choices<Reciter>),
    Sets(Choices<Recitation>),
    Surahs {
        code: String,
        choices: Choices<SurahId>,
    },
}

impl Screen {
    pub fn selection(&self) -> Option<String> {
        match self {
            Self::Installed(rows) => rows
                .selected()
                .map(|r| format!("{} · {}", surahs::name(r.surah), r.reciter)),
            Self::Search(_) => None,
            Self::Reciters(rows) => rows.selected().map(|r| format!("{} · {}", r.name, r.code)),
            Self::Sets(rows) => rows.selected().map(|r| format!("{} · {}", r.code, r.style)),
            Self::Surahs { choices, .. } => choices.selected().map(|id| surahs::name(*id).into()),
        }
    }

    pub fn has_selection(&self) -> bool {
        match self {
            Self::Installed(rows) => rows.selected().is_some(),
            Self::Search(_) => true,
            Self::Reciters(rows) => rows.selected().is_some(),
            Self::Sets(rows) => rows.selected().is_some(),
            Self::Surahs { choices, .. } => choices.selected().is_some(),
        }
    }

    pub fn primary_label(&self) -> &'static str {
        match self {
            Self::Installed(_) => "action-play",
            Self::Search(_) => "action-find",
            Self::Reciters(_) | Self::Sets(_) => "action-select",
            Self::Surahs { .. } => "action-stream",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Installed(_) => "recordings",
            Self::Search(_) => "catalog-search",
            Self::Reciters(_) => "reciters",
            Self::Sets(_) => "recitations",
            Self::Surahs { .. } => "surahs",
        }
    }

    pub fn select(&mut self, id: &RowId) -> bool {
        match (self, id) {
            (Self::Installed(rows), RowId::Recording(surah, installation, digest)) => {
                rows.select(|r| {
                    r.surah == *surah && r.installation == *installation && r.digest == *digest
                })
            }
            (Self::Reciters(rows), RowId::Reciter(code)) => rows.select(|r| r.code == *code),
            (Self::Sets(rows), RowId::Set(code)) => rows.select(|r| r.code == *code),
            (Self::Surahs { choices, .. }, RowId::Surah(id)) => choices.select(|surah| surah == id),
            _ => false,
        }
    }

    pub fn navigate(&mut self, key: KeyCode) {
        match self {
            Self::Installed(rows) => rows.navigate(key),
            Self::Reciters(rows) => rows.navigate(key),
            Self::Sets(rows) => rows.navigate(key),
            Self::Surahs { choices, .. } => choices.navigate(key),
            Self::Search(_) => (),
        }
    }

    pub fn scroll(&mut self, delta: isize) {
        match self {
            Self::Installed(rows) => rows.scroll(delta),
            Self::Reciters(rows) => rows.scroll(delta),
            Self::Sets(rows) => rows.scroll(delta),
            Self::Surahs { choices, .. } => choices.scroll(delta),
            Self::Search(_) => (),
        }
    }
}

pub(super) struct Browser {
    profile: PathBuf,
    language: Language,
    pub offline: bool,
    preferred: Option<SurahId>,
    screens: Vec<Layer<Screen>>,
    pending: Option<Pending>,
    pub status: Option<String>,
}

struct Pending {
    events: Receiver<Event>,
    label: String,
    action: Action,
}

enum Response {
    Reciters(Vec<Reciter>),
    Sets(Vec<Recitation>),
    Installed(i64),
    Playing(Box<Playback>),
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

pub(super) enum Outcome {
    Stay,
    Close,
    Playing(Box<Playback>),
    Failed(String, Option<Action>),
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
        })
    }

    pub fn screen(&self) -> &Screen {
        &self
            .screens
            .last()
            .expect("recording list stays open")
            .content
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self
            .screens
            .last_mut()
            .expect("recording list stays open")
            .content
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

    pub fn downloading(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.action == Action::Download)
    }

    pub fn pending_label(&self) -> Option<&str> {
        self.pending.as_ref().map(|p| p.label.as_str())
    }

    fn start(
        &mut self,
        action: Action,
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
            Ok(Response::Playing(player)) => return Ok(Outcome::Playing(player)),
            Ok(Response::Installed(id)) => {
                let rows = AudioLibrary::local_entries(&self.profile)?;
                let selected = rows.iter().position(|r| r.installation == Some(id));
                self.screens = vec![Layer::new(Screen::Installed(Choices::new(rows, selected)))];
                self.status = Some(messages.text("available-offline").into_owned());
            }
            Err(Failure::RevisionChanged) => {
                self.reload_changed_recording()?;
                return Ok(Outcome::Failed(
                    messages.text("audio-revision-changed").into_owned(),
                    Some(Action::Restart),
                ));
            }
            Err(Failure::BackendUnavailable) => {
                return Ok(Outcome::Failed(
                    messages.text("audio-need-player").into_owned(),
                    None,
                ));
            }
            Err(Failure::Other(message)) => {
                let retry = (action == Action::Download).then_some(Action::Download);
                return Ok(Outcome::Failed(message, retry));
            }
        }
        Ok(Outcome::Stay)
    }

    fn push(&mut self, screen: Screen) {
        self.screens.push(Layer::new(screen));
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
        action: Action,
        messages: &Messages,
        playback: &mut Option<Box<Playback>>,
    ) -> StoreResult<Outcome> {
        if self.busy() {
            return Ok(Outcome::Stay);
        }
        self.status = None;
        if action == Action::Back {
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
            (Screen::Installed(_), Action::Catalog) => {
                if offline {
                    return Err(messages.text("audio-offline").into_owned().into());
                }
                self.push(Screen::Search(String::new()));
            }
            (Screen::Installed(choices), Action::Primary | Action::Restart) => {
                if let Some(row) = choices.selected() {
                    let surah = row.surah;
                    let id = row.installation;
                    let digest = row.digest.clone();
                    stop(playback)?;
                    self.start(action, label, loading(), move |_| {
                        Ok(Response::Playing(Box::new(Playback::local_revision(
                            &profile,
                            surah,
                            id,
                            &digest,
                            action == Action::Restart,
                        )?)))
                    });
                }
            }
            (Screen::Search(query), Action::Primary) => {
                let query = query.trim().to_owned();
                self.start(action, query.clone(), loading(), move |_| {
                    Ok(Response::Reciters(
                        network()?.reciters((!query.is_empty()).then_some(query.as_str()))?,
                    ))
                });
            }
            (Screen::Reciters(choices), Action::Primary) => {
                if let Some(reciter) = choices.selected() {
                    let code = reciter.code.clone();
                    self.start(action, label, loading(), move |_| {
                        Ok(Response::Sets(network()?.recitations(&code, None)?))
                    });
                }
            }
            (Screen::Sets(choices), Action::Primary) => {
                if let Some(set) = choices.selected() {
                    let index = set.surahs.iter().position(|id| Some(*id) == preferred);
                    self.push(Screen::Surahs {
                        code: set.code.clone(),
                        choices: Choices::new(set.surahs.clone(), index),
                    });
                }
            }
            (
                Screen::Surahs { code, choices },
                Action::Primary | Action::Restart | Action::Download,
            ) => {
                if let Some(&surah) = choices.selected() {
                    let code = code.clone();
                    let label = format!("{} · {code}", surahs::name(surah));
                    if action == Action::Download {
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
                    } else {
                        stop(playback)?;
                        self.start(action, label, loading(), move |_| {
                            let record = network()?.resolve(&code, surah)?;
                            Ok(Response::Playing(Box::new(Playback::stream(
                                &profile,
                                record,
                                action == Action::Restart,
                                None,
                            )?)))
                        });
                    }
                }
            }
            _ => (),
        }
        Ok(Outcome::Stay)
    }
}

pub(super) fn stop(playback: &mut Option<Box<Playback>>) -> StoreResult<()> {
    if let Some(player) = playback {
        player.checkpoint()?;
    }
    *playback = None;
    Ok(())
}

pub(super) fn recording_status(recording: &RecordingEntry) -> &'static str {
    match (recording.available, recording.active) {
        (false, _) => "reinstall",
        (true, false) => "installed",
        (true, true) => "active-local",
    }
}

pub(super) fn details(screen: &Screen, messages: &Messages) -> Option<String> {
    match screen {
        Screen::Installed(rows) => rows.selected().map(|r| {
            format!(
                "{} · {}\n{}\n{}\nSHA-256 {}",
                surahs::name(r.surah),
                r.reciter,
                r.code,
                messages.text(recording_status(r)),
                r.digest,
            )
        }),
        Screen::Reciters(rows) => rows.selected().map(|r| format!("{}\n{}", r.name, r.code)),
        Screen::Sets(rows) => rows.selected().map(|r| {
            format!(
                "{}\n{}\n{}\n{}",
                r.reciter.name,
                r.code,
                r.style,
                r.riwayahs.join(", "),
            )
        }),
        Screen::Surahs { code, choices } => choices
            .selected()
            .map(|id| format!("{} · {}\n{code}", id.number(), surahs::name(*id),)),
        Screen::Search(_) => None,
    }
}
