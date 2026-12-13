use std::rc::Rc;

use crossterm::event::KeyCode;
use saleh_reader::SurahId;
use saleh_recitation::{Recitation, Reciter};

use crate::audio_library::RecordingEntry;
use crate::tui::hit::RowId;
use crate::tui::messages::Messages;
use crate::tui::queue::Track;
use crate::tui::surahs;
use crate::tui::ui::list::Choices;

use crate::catalogs::Freshness;

use super::collection::ItemRow;
use super::shelf::{
    CatalogRow, EntryRow, SectionRow, Shelf, fetched_time, freshness_key, trust_key,
};

pub(super) enum Screen {
    Installed(Choices<RecordingEntry>),
    Catalogs(Choices<CatalogRow>),
    Sections {
        shelf: Rc<Shelf>,
        choices: Choices<SectionRow>,
    },
    Entries {
        shelf: Rc<Shelf>,
        choices: Choices<EntryRow>,
    },
    /// The items of a collection, which play in order as a queue.
    Collection {
        shelf: Rc<Shelf>,
        entry: String,
        choices: Choices<ItemRow>,
    },
    /// The surahs of an entry that plays files listed in the catalog.
    Tracks {
        shelf: Rc<Shelf>,
        entry: String,
        choices: Choices<SurahId>,
    },
    Search(String),
    Reciters(Choices<Reciter>),
    Sets(Choices<Recitation>),
    Surahs {
        code: String,
        reciter: String,
        choices: Choices<SurahId>,
    },
    /// The play queue, in play order.
    Queue(Choices<Track>),
}

impl Screen {
    pub fn selected_row(&self) -> Option<RowId> {
        match self {
            Self::Installed(rows) => rows
                .selected()
                .map(|r| RowId::Recording(r.surah, r.installation, r.digest.clone())),
            Self::Reciters(rows) => rows.selected().map(|r| RowId::Reciter(r.code.clone())),
            Self::Sets(rows) => rows.selected().map(|r| RowId::Set(r.code.clone())),
            Self::Surahs { choices, .. } | Self::Tracks { choices, .. } => {
                choices.selected().copied().map(RowId::Surah)
            }
            Self::Catalogs(rows) => rows.selected().map(|r| RowId::Catalog(catalog_id(r))),
            Self::Sections { choices, .. } => choices
                .selected()
                .map(|r| RowId::CatalogSection(r.id.clone())),
            Self::Entries { choices, .. } => choices.selected().map(|r| RowId::Entry(r.id.clone())),
            Self::Collection { choices, .. } => choices.cursor.selected().map(RowId::Item),
            Self::Queue(choices) => choices.cursor.selected().map(RowId::Queued),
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
            Self::Tracks {
                shelf,
                entry,
                choices,
            } => choices.selected().map(|id| {
                let title = shelf.entry(entry).map(|e| e.title(shelf.language));
                format!("{} · {}", surahs::name(*id), title.unwrap_or_default())
            }),
            Self::Catalogs(rows) => rows.selected().and_then(|r| match r {
                CatalogRow::Catalog(item) => Some(item.title.clone()),
                CatalogRow::Search => None,
            }),
            Self::Sections { choices, .. } => choices.selected().map(|r| r.title.clone()),
            Self::Entries { choices, .. } => choices.selected().map(|r| r.title.clone()),
            Self::Collection { choices, .. } => choices.selected().map(|r| r.title.clone()),
            Self::Queue(choices) => choices.selected().map(Track::label),
        }
    }

    pub fn has_selection(&self) -> bool {
        match self {
            Self::Installed(rows) => rows.selected().is_some(),
            Self::Search(_) => true,
            Self::Reciters(rows) => rows.selected().is_some(),
            Self::Sets(rows) => rows.selected().is_some(),
            Self::Surahs { choices, .. } | Self::Tracks { choices, .. } => {
                choices.selected().is_some()
            }
            Self::Catalogs(rows) => rows.selected().is_some(),
            Self::Sections { choices, .. } => choices.selected().is_some(),
            Self::Entries { choices, .. } => choices.selected().is_some(),
            Self::Collection { choices, .. } => choices.selected().is_some(),
            Self::Queue(choices) => choices.selected().is_some(),
        }
    }

    pub fn primary_label(&self) -> &'static str {
        match self {
            Self::Installed(_) | Self::Queue(_) | Self::Collection { .. } => "action-play",
            Self::Search(_) => "action-find",
            Self::Reciters(_) | Self::Sets(_) => "action-select",
            Self::Surahs { .. } | Self::Tracks { .. } => "action-stream",
            Self::Catalogs(_) | Self::Sections { .. } => "action-open",
            Self::Entries { choices, .. } => match choices.selected().map(|r| r.kind) {
                Some("entry-recording") => "action-stream",
                Some("entry-recitation") => "action-select",
                Some("entry-collection") => "action-open",
                _ => "action-details",
            },
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Installed(_) => "recordings",
            Self::Search(_) => "catalog-search",
            Self::Reciters(_) => "reciters",
            Self::Sets(_) => "recitations",
            Self::Surahs { .. } | Self::Tracks { .. } => "surahs",
            Self::Catalogs(_) => "catalogs",
            Self::Sections { .. } => "catalog-sections",
            Self::Entries { .. } => "catalog-entries",
            Self::Collection { .. } => "collection",
            Self::Queue(_) => "queue",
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
            (Self::Surahs { choices, .. } | Self::Tracks { choices, .. }, RowId::Surah(id)) => {
                choices.select(|surah| surah == id)
            }
            (Self::Catalogs(rows), RowId::Catalog(id)) => rows.select(|r| catalog_id(r) == *id),
            (Self::Sections { choices, .. }, RowId::CatalogSection(id)) => {
                choices.select(|r| r.id == *id)
            }
            (Self::Entries { choices, .. }, RowId::Entry(id)) => choices.select(|r| r.id == *id),
            (Self::Collection { choices, .. }, RowId::Item(index))
                if *index < choices.rows.len() =>
            {
                choices.cursor.select(Some(*index));
                true
            }
            (Self::Queue(choices), RowId::Queued(index)) if *index < choices.rows.len() => {
                choices.cursor.select(Some(*index));
                true
            }
            _ => false,
        }
    }

    pub fn navigate(&mut self, key: KeyCode) {
        match self {
            Self::Installed(rows) => rows.navigate(key),
            Self::Reciters(rows) => rows.navigate(key),
            Self::Sets(rows) => rows.navigate(key),
            Self::Surahs { choices, .. } | Self::Tracks { choices, .. } => choices.navigate(key),
            Self::Catalogs(rows) => rows.navigate(key),
            Self::Sections { choices, .. } => choices.navigate(key),
            Self::Entries { choices, .. } => choices.navigate(key),
            Self::Collection { choices, .. } => choices.navigate(key),
            Self::Queue(choices) => choices.navigate(key),
            Self::Search(_) => (),
        }
    }

    pub fn scroll(&mut self, delta: isize) {
        match self {
            Self::Installed(rows) => rows.scroll(delta),
            Self::Reciters(rows) => rows.scroll(delta),
            Self::Sets(rows) => rows.scroll(delta),
            Self::Surahs { choices, .. } | Self::Tracks { choices, .. } => choices.scroll(delta),
            Self::Catalogs(rows) => rows.scroll(delta),
            Self::Sections { choices, .. } => choices.scroll(delta),
            Self::Entries { choices, .. } => choices.scroll(delta),
            Self::Collection { choices, .. } => choices.scroll(delta),
            Self::Queue(choices) => choices.scroll(delta),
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
        Screen::Surahs {
            code,
            reciter,
            choices,
        } => choices
            .selected()
            .map(|id| format!("{} · {}\n{reciter}\n{code}", id.number(), surahs::name(*id))),
        Screen::Queue(choices) => choices.selected().map(|track| {
            let state = if track.streaming() {
                "audio-stream"
            } else {
                "audio-local"
            };
            format!(
                "{}\n{}\n\n{}",
                surahs::name(track.surah),
                track.reciter,
                messages.text(state)
            )
        }),
        Screen::Tracks {
            shelf,
            entry,
            choices,
        } => choices.selected().map(|id| {
            let found = shelf.entry(entry);
            let title = found.map(|e| e.title(shelf.language)).unwrap_or_default();
            format!(
                "{} · {}\n{title}\n\n{}",
                id.number(),
                surahs::name(*id),
                shelf.about(found, messages)
            )
        }),
        Screen::Catalogs(rows) => rows.selected().map(|row| match row {
            CatalogRow::Catalog(item) if item.mine.is_some() => format!(
                "{}\n{}\n\n{}",
                item.title,
                item.hint(messages),
                messages.text("mine-about")
            ),
            CatalogRow::Catalog(item) => {
                let mut lines = vec![
                    item.title.clone(),
                    item.source.clone(),
                    String::new(),
                    format!(
                        "{}: {}",
                        messages.text("catalog-trust"),
                        messages.text(trust_key(item.trust))
                    ),
                    format!(
                        "{}: {}",
                        messages.text("status"),
                        messages.text(if item.failed {
                            "catalog-failed"
                        } else {
                            freshness_key(item.freshness)
                        })
                    ),
                ];
                if let Some(at) = item
                    .fetched_at
                    .filter(|_| item.freshness != Freshness::Local)
                {
                    lines.push(format!(
                        "{}: {}",
                        messages.text("catalog-fetched"),
                        fetched_time(at)
                    ));
                }
                lines.join("\n")
            }
            CatalogRow::Search => {
                let mut text = messages.text("catalog-search-note").into_owned();
                if rows.rows.len() == 2 {
                    text.push_str("\n\n");
                    text.push_str(&messages.text("catalogs-empty"));
                }
                text
            }
        }),
        Screen::Sections { shelf, choices } => choices.selected().map(|r| {
            format!(
                "{}\n{}\n\n{}",
                r.title,
                messages.format("catalog-entry-count", &[("count", &r.count.to_string())]),
                shelf.about(None, messages)
            )
        }),
        Screen::Entries { shelf, choices } => choices.selected().map(|r| {
            let entry = shelf.entry(&r.id);
            let root = &shelf.opened.loaded.catalog.root;
            let kind = messages.text(r.kind);
            let kind = if r.hint.is_empty() {
                kind.into_owned()
            } else {
                format!("{kind} · {}", r.hint)
            };
            format!(
                "{}\n{kind}\n{}/{}\n\n{}",
                r.title,
                root.id,
                r.id,
                shelf.about(entry, messages)
            )
        }),
        Screen::Collection {
            shelf,
            entry,
            choices,
        } => choices.selected().map(|item| {
            let mut lines = vec![item.title.clone(), item.target()];
            let surahs = item.surah_hint();
            if !surahs.is_empty() {
                lines.push(format!("{}: {surahs}", messages.text("surahs")));
            }
            lines.push(String::new());
            lines.push(if item.missing {
                messages
                    .format("collection-missing", &[("catalog", &item.catalog)])
                    .into_owned()
            } else {
                messages.text("collection-plays-from").into_owned()
            });
            let collection = shelf.entry(entry);
            let title = collection
                .map(|e| e.title(shelf.language))
                .unwrap_or_default();
            lines.push(String::new());
            lines.push(format!(
                "{title} · {}",
                messages.format(
                    "collection-count",
                    &[("count", &choices.rows.len().to_string())]
                )
            ));
            lines.push(shelf.about(collection, messages));
            lines.join("\n")
        }),
        Screen::Search(_) => None,
    }
}

pub(super) fn catalog_id(row: &CatalogRow) -> Option<String> {
    match row {
        CatalogRow::Catalog(item) => Some(item.id.clone()),
        CatalogRow::Search => None,
    }
}
