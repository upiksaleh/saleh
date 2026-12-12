use crossterm::event::KeyCode;
use saleh_reader::SurahId;
use saleh_recitation::{Recitation, Reciter};

use crate::audio_library::RecordingEntry;
use crate::tui::hit::RowId;
use crate::tui::messages::Messages;
use crate::tui::surahs;
use crate::tui::ui::list::Choices;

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
    pub fn selected_row(&self) -> Option<RowId> {
        match self {
            Self::Installed(rows) => rows
                .selected()
                .map(|r| RowId::Recording(r.surah, r.installation, r.digest.clone())),
            Self::Reciters(rows) => rows.selected().map(|r| RowId::Reciter(r.code.clone())),
            Self::Sets(rows) => rows.selected().map(|r| RowId::Set(r.code.clone())),
            Self::Surahs { choices, .. } => choices.selected().copied().map(RowId::Surah),
            Self::Search(_) => None,
        }
    }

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
