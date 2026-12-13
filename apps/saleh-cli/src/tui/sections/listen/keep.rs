//! Saving the selection to My catalog, adding it to a playlist there, and
//! taking it out again.

use std::rc::Rc;

use saleh_catalog::{CollectionEntry, Entry};
use saleh_recitation::Recitation;

use crate::catalogs::store::Kind;
use crate::catalogs::{Catalogs, mine, now};
use crate::profile::StoreResult;
use crate::tui::commands::Keep;
use crate::tui::messages::Messages;
use crate::tui::surahs;
use crate::tui::ui::list::Choices;

use super::screen::Screen;
use super::shelf::Shelf;
use super::{Browser, collection};

/// What saving the selection to My catalog would save.
pub(in crate::tui) enum Saving {
    /// An entry of another catalog, copied with its references.
    Copy { catalog: String, entry: Box<Entry> },
    /// An MP3Quran recitation, saved as a favourite reciter.
    Favorite(Box<Recitation>),
}

/// What taking the selection out of My catalog would remove.
pub(in crate::tui) enum Removing {
    Entry {
        id: String,
        title: String,
    },
    Item {
        list: String,
        index: usize,
        title: String,
    },
}

fn is_mine(shelf: &Shelf) -> bool {
    shelf.opened.record.kind == Kind::Mine
}

impl Browser {
    /// The screen under the top one.
    fn parent(&self) -> Option<&Screen> {
        let count = self.screens.len();
        (count >= 2).then(|| &self.screens[count - 2].content)
    }

    pub(super) fn keep(&self) -> Keep {
        if self.removing().is_some() {
            Keep::Remove
        } else if self.saving().is_some() {
            Keep::Save
        } else {
            Keep::Nothing
        }
    }

    pub(super) fn listable(&self) -> bool {
        self.playlist_item().is_some()
    }

    pub fn saving(&self) -> Option<Saving> {
        match self.screen() {
            Screen::Entries { shelf, choices } if !is_mine(shelf) => {
                let entry = shelf.entry(&choices.selected()?.id)?;
                match entry {
                    Entry::Edition(_) | Entry::Link(_) => None,
                    _ => Some(Saving::Copy {
                        catalog: shelf.opened.loaded.catalog.root.id.clone(),
                        entry: Box::new(entry.clone()),
                    }),
                }
            }
            Screen::Sets(choices) => Some(Saving::Favorite(Box::new(clone(choices.selected()?)))),
            Screen::Surahs { code, .. } => match self.parent()? {
                Screen::Sets(sets) => sets
                    .rows
                    .iter()
                    .find(|r| r.code == *code)
                    .map(|r| Saving::Favorite(Box::new(clone(r)))),
                Screen::Entries { shelf, choices } if !is_mine(shelf) => {
                    let entry = shelf.entry(&choices.selected()?.id)?;
                    Some(Saving::Copy {
                        catalog: shelf.opened.loaded.catalog.root.id.clone(),
                        entry: Box::new(entry.clone()),
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub fn removing(&self) -> Option<Removing> {
        match self.screen() {
            Screen::Entries { shelf, choices } if is_mine(shelf) => {
                let row = choices.selected()?;
                Some(Removing::Entry {
                    id: row.id.clone(),
                    title: row.title.clone(),
                })
            }
            Screen::Collection {
                shelf,
                entry,
                choices,
            } if is_mine(shelf) => {
                let index = choices.cursor.selected()?;
                let item = choices.rows.get(index)?;
                Some(Removing::Item {
                    list: entry.clone(),
                    index: item.position,
                    title: item.title.clone(),
                })
            }
            _ => None,
        }
    }

    /// The selection as an item of a playlist, with its name for the notice.
    pub fn playlist_item(&self) -> Option<(CollectionEntry, String)> {
        let item = |shelf: &Shelf, entry: &str, surah: Option<saleh_reader::SurahId>| {
            let found = shelf.entry(entry)?;
            let catalog = shelf.opened.loaded.catalog.root.id.clone();
            let title = found.title(shelf.language);
            let label = match surah {
                Some(surah) => format!("{} · {title}", surahs::name(surah)),
                None => title,
            };
            Some((
                CollectionEntry {
                    catalog: Some(catalog),
                    reference: entry.to_owned(),
                    surahs: match surah {
                        Some(surah) => Some(surah.number().to_string().parse().ok()?),
                        None => None,
                    },
                },
                label,
            ))
        };
        match self.screen() {
            Screen::Entries { shelf, choices } => {
                let id = &choices.selected()?.id;
                match shelf.entry(id)? {
                    Entry::Recording(_) | Entry::Recitation(_) => item(shelf, id, None),
                    _ => None,
                }
            }
            Screen::Tracks {
                shelf,
                entry,
                choices,
            } => item(shelf, entry, Some(*choices.selected()?)),
            Screen::Surahs { choices, .. } => match self.parent()? {
                Screen::Entries {
                    shelf,
                    choices: rows,
                } => item(shelf, &rows.selected()?.id, Some(*choices.selected()?)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Open My catalog again on every screen that shows it, keeping the
    /// selection where it was, after it changed.
    pub fn reload_mine(&mut self, messages: &Messages) -> StoreResult<()> {
        // The catalog list shows how many entries My catalog holds.
        for layer in &mut self.screens {
            if let Screen::Catalogs(choices) = &mut layer.content {
                let rows = super::shelf::catalog_rows(&self.profile, self.offline, messages)?;
                let selected = choices.cursor.selected().map(|i| i.min(rows.len() - 1));
                *choices = Choices::new(rows, selected);
            }
        }
        if !self
            .screens
            .iter()
            .any(|layer| shelf_of(&layer.content).is_some_and(is_mine))
        {
            return Ok(());
        }
        let catalogs = Catalogs::for_profile(&self.profile, true)?;
        let mut opened = catalogs.open_catalog(mine::ID, false, now())?;
        opened.record.title = messages.text("my-catalog").into_owned();
        let shelf = Rc::new(Shelf {
            opened,
            language: self.language.code(),
        });
        let profile = self.profile.clone();
        let mut keep = self.screens.len();
        for (index, layer) in self.screens.iter_mut().enumerate() {
            match &mut layer.content {
                Screen::Entries {
                    shelf: old,
                    choices,
                } if is_mine(old) => {
                    let rows = shelf.entries(None);
                    let selected = choices
                        .cursor
                        .selected()
                        .filter(|_| !rows.is_empty())
                        .map(|i| i.min(rows.len() - 1));
                    *choices = Choices::new(rows, selected);
                    *old = Rc::clone(&shelf);
                }
                Screen::Collection {
                    shelf: old,
                    entry,
                    choices,
                } if is_mine(old) => {
                    if shelf.entry(entry).is_none() {
                        keep = keep.min(index);
                        continue;
                    }
                    let rows = collection::items(&shelf, entry, &profile);
                    let selected = choices
                        .cursor
                        .selected()
                        .filter(|_| !rows.is_empty())
                        .map(|i| i.min(rows.len() - 1));
                    *choices = Choices::new(rows, selected);
                    *old = Rc::clone(&shelf);
                }
                content => {
                    if shelf_of(content).is_some_and(is_mine) {
                        keep = keep.min(index);
                    }
                }
            }
        }
        // A list that is gone takes the screens opened from it.
        self.screens.truncate(keep.max(1));
        Ok(())
    }
}

fn shelf_of(screen: &Screen) -> Option<&Shelf> {
    match screen {
        Screen::Sections { shelf, .. }
        | Screen::Entries { shelf, .. }
        | Screen::Collection { shelf, .. }
        | Screen::Tracks { shelf, .. } => Some(shelf),
        _ => None,
    }
}

fn clone(recitation: &Recitation) -> Recitation {
    Recitation {
        code: recitation.code.clone(),
        reciter: saleh_recitation::Reciter {
            code: recitation.reciter.code.clone(),
            name: recitation.reciter.name.clone(),
        },
        style: recitation.style.clone(),
        riwayahs: recitation.riwayahs.clone(),
        surahs: recitation.surahs.clone(),
    }
}
