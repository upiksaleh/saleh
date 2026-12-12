use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use crossterm::event::KeyCode;
use ratatui::widgets::ListState;
use saleh_reader::SurahId;
use saleh_recitation::{Recitation, Reciter};
use unicode_segmentation::UnicodeSegmentation;

use super::app::move_cursor;
use super::messages::{Language, Messages};
use crate::audio_library::{AudioLibrary, RecordingEntry, RevisionChanged};
use crate::playback::{BackendUnavailable, Playback};
use crate::profile::StoreResult;
use crate::{catalog, download};

pub(super) struct Choices<T> {
    pub rows: Vec<T>,
    pub cursor: ListState,
}

impl<T> Choices<T> {
    fn new(rows: Vec<T>, selected: Option<usize>) -> Self {
        let selected = selected.or_else(|| (!rows.is_empty()).then_some(0));
        Self {
            rows,
            cursor: ListState::default().with_selected(selected),
        }
    }

    fn selected(&self) -> Option<&T> {
        self.cursor.selected().and_then(|i| self.rows.get(i))
    }

    fn navigate(&mut self, key: KeyCode) {
        move_cursor(&mut self.cursor, self.rows.len(), key);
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

pub(super) struct Browser {
    profile: PathBuf,
    language: Language,
    pub offline: bool,
    preferred: Option<SurahId>,
    screens: Vec<Screen>,
    pending: Option<Receiver<Event>>,
    pub status: Option<String>,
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
    Localized(&'static str),
    Other(String),
}

pub(super) enum Action {
    Stay,
    Close,
    Playing(Box<Playback>),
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
            .position(|r| Some(r.surah) == preferred && r.active);
        Ok(Self {
            profile: profile.into(),
            language,
            offline,
            preferred,
            screens: vec![Screen::Installed(Choices::new(rows, index))],
            pending: None,
            status: None,
        })
    }

    pub fn screen(&self) -> &Screen {
        self.screens.last().expect("recording list stays open")
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        self.screens.last_mut().expect("recording list stays open")
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn editing(&self) -> bool {
        !self.busy() && matches!(self.screen(), Screen::Search(_))
    }

    fn start(
        &mut self,
        status: String,
        task: impl FnOnce(&Sender<Event>) -> StoreResult<Response> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status = Some(status);
        std::thread::spawn(move || {
            let result = task(&tx).map_err(|e| {
                if e.is::<RevisionChanged>() {
                    Failure::Localized("audio-revision-changed")
                } else if e.is::<BackendUnavailable>() {
                    Failure::Localized("audio-need-player")
                } else {
                    Failure::Other(e.to_string())
                }
            });
            let _ = tx.send(Event::Done(result));
        });
    }

    pub fn poll(&mut self, messages: &Messages) -> StoreResult<Action> {
        let Some(rx) = &self.pending else {
            return Ok(Action::Stay);
        };
        let result = loop {
            match rx.try_recv() {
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
                Err(TryRecvError::Empty) => return Ok(Action::Stay),
                Err(TryRecvError::Disconnected) => {
                    break Err(Failure::Other(
                        messages.text("audio-interrupted").into_owned(),
                    ));
                }
            }
        };
        self.pending = None;
        self.status = None;
        match result {
            Ok(Response::Reciters(rows)) => self
                .screens
                .push(Screen::Reciters(Choices::new(rows, None))),
            Ok(Response::Sets(rows)) => self.screens.push(Screen::Sets(Choices::new(rows, None))),
            Ok(Response::Playing(player)) => return Ok(Action::Playing(player)),
            Ok(Response::Installed(id)) => {
                let rows = AudioLibrary::local_entries(&self.profile)?;
                let selected = rows.iter().position(|r| r.installation == Some(id));
                self.screens = vec![Screen::Installed(Choices::new(rows, selected))];
                self.status = Some(messages.text("available-offline").into_owned());
            }
            Err(Failure::Localized(key)) => return Err(messages.text(key).into_owned().into()),
            Err(Failure::Other(message)) => return Err(message.into()),
        }
        Ok(Action::Stay)
    }

    pub fn key(
        &mut self,
        key: KeyCode,
        messages: &Messages,
        playback: &mut Option<Box<Playback>>,
    ) -> StoreResult<Action> {
        if self.busy() {
            return Ok(Action::Stay);
        }
        self.status = None;
        if key == KeyCode::Esc {
            return if self.screens.len() > 1 {
                self.screens.pop();
                Ok(Action::Stay)
            } else {
                Ok(Action::Close)
            };
        }
        let offline = self.offline;
        let language = self.language;
        let preferred = self.preferred;
        let network = move || catalog::online(offline, language);
        let profile = self.profile.clone();
        let loading = || messages.text("audio-loading").into_owned();
        match self.screen_mut() {
            Screen::Installed(choices) => match key {
                KeyCode::Char('/') => {
                    if offline {
                        return Err(messages.text("audio-offline").into_owned().into());
                    }
                    self.screens.push(Screen::Search(String::new()));
                }
                KeyCode::Enter | KeyCode::Char('0') => {
                    if let Some(row) = choices.selected() {
                        let surah = row.surah;
                        let id = row.installation;
                        stop(playback)?;
                        self.start(loading(), move |_| {
                            Ok(Response::Playing(Box::new(Playback::local(
                                &profile,
                                surah,
                                id,
                                key == KeyCode::Char('0'),
                                None,
                            )?)))
                        });
                    }
                }
                code => choices.navigate(code),
            },
            Screen::Search(query) => match key {
                KeyCode::Enter => {
                    let query = query.trim().to_owned();
                    self.start(loading(), move |_| {
                        Ok(Response::Reciters(
                            network()?.reciters((!query.is_empty()).then_some(query.as_str()))?,
                        ))
                    });
                }
                KeyCode::Backspace => {
                    if let Some((start, _)) = query.grapheme_indices(true).next_back() {
                        query.truncate(start);
                    }
                }
                KeyCode::Char(c) if !c.is_control() => query.push(c),
                _ => (),
            },
            Screen::Reciters(choices) => {
                if key == KeyCode::Enter {
                    if let Some(reciter) = choices.selected() {
                        let code = reciter.code.clone();
                        self.start(loading(), move |_| {
                            Ok(Response::Sets(network()?.recitations(&code, None)?))
                        });
                    }
                } else {
                    choices.navigate(key);
                }
            }
            Screen::Sets(choices) => {
                if key == KeyCode::Enter {
                    if let Some(set) = choices.selected() {
                        let index = set.surahs.iter().position(|id| Some(*id) == preferred);
                        let screen = Screen::Surahs {
                            code: set.code.clone(),
                            choices: Choices::new(set.surahs.clone(), index),
                        };
                        self.screens.push(screen);
                    }
                } else {
                    choices.navigate(key);
                }
            }
            Screen::Surahs { code, choices } => match key {
                KeyCode::Enter | KeyCode::Char('0' | 'd') => {
                    if let Some(&surah) = choices.selected() {
                        let code = code.clone();
                        if key == KeyCode::Char('d') {
                            self.start(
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
                            self.start(loading(), move |_| {
                                let record = network()?.resolve(&code, surah)?;
                                Ok(Response::Playing(Box::new(Playback::stream(
                                    &profile,
                                    record,
                                    key == KeyCode::Char('0'),
                                    None,
                                )?)))
                            });
                        }
                    }
                }
                code => choices.navigate(code),
            },
        }
        Ok(Action::Stay)
    }
}

pub(super) fn stop(playback: &mut Option<Box<Playback>>) -> StoreResult<()> {
    if let Some(player) = playback {
        player.checkpoint()?;
    }
    *playback = None;
    Ok(())
}
