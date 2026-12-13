//! A catalog collection: the items it lists, and the play queue they make.

use std::collections::HashMap;
use std::path::Path;

use saleh_catalog::source::{Play, playlist, resolve};
use saleh_catalog::{Catalog, Entry};
use saleh_reader::SurahId;

use crate::catalogs::{self, Catalogs, Opened};
use crate::profile::StoreResult;
use crate::tui::queue::{Source, Track};
use crate::tui::surahs;

use super::shelf::Shelf;

/// One item of a collection, as its list shows it.
#[derive(Clone)]
pub(super) struct ItemRow {
    /// Where the item stands in the collection.
    pub position: usize,
    /// The catalog the item comes from.
    pub catalog: String,
    pub entry: String,
    /// The entry's title, or its ID when its catalog cannot be read.
    pub title: String,
    /// The surahs the item names; empty means the whole entry.
    pub surahs: Vec<SurahId>,
    /// The item comes from a catalog this profile has not added.
    pub missing: bool,
}

impl ItemRow {
    pub fn target(&self) -> String {
        format!("{}/{}", self.catalog, self.entry)
    }

    /// `Al-Kahf`, or `112–114` for a range.
    pub fn surah_hint(&self) -> String {
        match self.surahs.as_slice() {
            [] => String::new(),
            [only] => surahs::name(*only).into(),
            [first, .., last]
                if usize::from(last.number() - first.number()) + 1 == self.surahs.len() =>
            {
                format!("{}–{}", first.number(), last.number())
            }
            many => many
                .iter()
                .map(|s| s.number().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// The items of collection `id`, read without the network.
pub(super) fn items(shelf: &Shelf, id: &str, profile: &Path) -> Vec<ItemRow> {
    let catalog = &shelf.opened.loaded.catalog;
    let own = catalog.root.id.as_str();
    let Some(steps) = playlist(catalog, id) else {
        return Vec::new();
    };
    let saved = Catalogs::for_profile(profile, true).ok();
    let mut others: HashMap<String, Option<Opened>> = HashMap::new();
    steps
        .into_iter()
        .enumerate()
        .map(|(position, step)| {
            let source = step.catalog.clone().filter(|c| c != own);
            let (title, missing) = match &source {
                None => (
                    catalog.entry(&step.entry).map(|e| e.title(shelf.language)),
                    false,
                ),
                Some(other) => {
                    let added = saved
                        .as_ref()
                        .and_then(|c| c.store.get(other).ok().flatten())
                        .is_some();
                    let opened = others.entry(other.clone()).or_insert_with(|| {
                        let catalogs = saved.as_ref().filter(|_| added)?;
                        catalogs.open_catalog(other, false, catalogs::now()).ok()
                    });
                    let title = opened.as_ref().and_then(|o| {
                        o.loaded
                            .catalog
                            .entry(&step.entry)
                            .map(|e| e.title(shelf.language))
                    });
                    (title, !added)
                }
            };
            ItemRow {
                position,
                catalog: source.unwrap_or_else(|| own.to_owned()),
                title: title.unwrap_or_else(|| step.entry.clone()),
                entry: step.entry,
                surahs: step.surahs,
                missing,
            }
        })
        .collect()
}

/// The queue a collection makes, and the items that could not join it.
pub(super) struct Built {
    pub tracks: Vec<Track>,
    /// Where the chosen item's first track stands in `tracks`.
    pub start: usize,
    /// `catalog/entry`, with the reason, or `None` when the catalog is not added.
    pub skipped: Vec<(String, Option<String>)>,
}

/// Resolve every item into tracks; this may use the network.
pub(super) fn build(
    profile: &Path,
    offline: bool,
    language: &'static str,
    items: &[ItemRow],
    from: usize,
) -> StoreResult<Built> {
    let catalogs = Catalogs::for_profile(profile, offline)?;
    let mut opened: HashMap<String, Result<Opened, String>> = HashMap::new();
    let mut built = Built {
        tracks: Vec::new(),
        start: 0,
        skipped: Vec::new(),
    };
    let mut started = false;
    for (index, item) in items.iter().enumerate() {
        if index >= from && !started {
            built.start = built.tracks.len();
        }
        if item.missing {
            built.skipped.push((item.target(), None));
            continue;
        }
        let catalog = opened.entry(item.catalog.clone()).or_insert_with(|| {
            catalogs
                .open_catalog(&item.catalog, false, catalogs::now())
                .map_err(|e| e.to_string())
        });
        let catalog = match catalog {
            Ok(opened) => &opened.loaded.catalog,
            Err(error) => {
                built.skipped.push((item.target(), Some(error.clone())));
                continue;
            }
        };
        let Some(entry) = catalog.entry(&item.entry) else {
            let error = format!("catalog {} has no entry {}", item.catalog, item.entry);
            built.skipped.push((item.target(), Some(error)));
            continue;
        };
        let surahs: Vec<Option<SurahId>> = match (item.surahs.is_empty(), entry) {
            (false, _) => item.surahs.iter().copied().map(Some).collect(),
            (true, Entry::Recitation(e)) => e.surahs.surahs().iter().copied().map(Some).collect(),
            (true, _) => vec![None],
        };
        for surah in surahs {
            match track(catalog, entry, surah, language) {
                Ok(track) => {
                    started |= index >= from;
                    built.tracks.push(track);
                }
                Err(error) => {
                    let label = match surah {
                        Some(surah) => format!("{} {}", item.target(), surah.number()),
                        None => item.target(),
                    };
                    built.skipped.push((label, Some(error.to_string())));
                }
            }
        }
    }
    if !started {
        built.start = 0;
    }
    Ok(built)
}

/// The track for one surah of a catalog entry.
pub(super) fn track(
    catalog: &Catalog,
    entry: &Entry,
    surah: Option<SurahId>,
    language: &str,
) -> StoreResult<Track> {
    match resolve(catalog, entry.id(), surah)? {
        Play::Provider {
            provider,
            code,
            surah,
        } => {
            if provider != "mp3quran" {
                return Err(format!("provider {provider} is not supported by this version").into());
            }
            let reciter = match entry {
                Entry::Recitation(e) => e.reciter.name.get(language).to_owned(),
                _ => entry.title(language),
            };
            Ok(Track {
                surah,
                reciter,
                source: Source::Mp3Quran(code),
            })
        }
        Play::Media(file) => {
            let track = catalogs::play::media_track(catalog, entry, file, language)?;
            let reciter = if track.reciter.is_empty() {
                entry.title(language)
            } else {
                track.reciter.clone()
            };
            Ok(Track {
                surah: track.surah,
                reciter,
                source: Source::Media {
                    track,
                    hosts: catalog.root.media_hosts.clone(),
                },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::tempdir;

    use super::{Shelf, build, items};
    use crate::catalogs::{self, Catalogs};
    use crate::tui::queue::Source;

    const FIXTURES: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/saleh-catalog/tests/fixtures"
    );

    /// The sharded sample catalog, plus a file catalog whose collection reaches into it.
    fn collection_profile(profile: &Path) {
        let catalogs = Catalogs::for_profile(profile, true).unwrap();
        let site = profile.join("site");
        for file in ["catalog.json", "mp3quran/id.json"] {
            let target = site.join(file);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(Path::new(FIXTURES).join("sharded").join(file), target).unwrap();
        }
        let inline = std::fs::read_to_string(Path::new(FIXTURES).join("inline/catalog.json"))
            .unwrap()
            .replace(
                r#"{"catalog": "saleh", "ref""#,
                r#"{"catalog": "saleh-sample", "ref": "mahmoud-husary-r1", "surahs": "112-113"},
        {"catalog": "teman-ahmad", "ref""#,
            );
        let file = profile.join("ahmad.json");
        std::fs::write(&file, inline).unwrap();
        for source in [&site, &file] {
            let preview = catalogs
                .preview(source.to_str().unwrap(), None, 1_797_130_800)
                .unwrap();
            catalogs.add(&preview).unwrap();
        }
    }

    #[test]
    fn collection_queue_mixes_provider_and_media_tracks_and_skips_missing_catalogs() {
        let temp = tempdir().unwrap();
        let profile = temp.path();
        collection_profile(profile);
        let catalogs = Catalogs::for_profile(profile, true).unwrap();
        let shelf = Shelf {
            opened: catalogs
                .open_catalog("contoh-ahmad", false, catalogs::now())
                .unwrap(),
            language: "en",
        };
        let rows = items(&shelf, "jumat", profile);
        let listed: Vec<_> = rows.iter().map(|r| (r.target(), r.missing)).collect();
        assert_eq!(
            listed,
            [
                ("contoh-ahmad/husary-murattal".to_owned(), false),
                ("saleh-sample/mahmoud-husary-r1".to_owned(), false),
                ("teman-ahmad/mishari-alafasy-r1".to_owned(), true),
                ("contoh-ahmad/ayat-kursi".to_owned(), false),
            ]
        );
        assert_eq!(rows[1].title, "Mahmoud Khalil Al-Hussary");
        assert_eq!(rows[1].surah_hint(), "112–113");

        let built = build(profile, true, "en", &rows, 0).unwrap();
        let tracks: Vec<_> = built
            .tracks
            .iter()
            .map(|t| {
                let source = match &t.source {
                    Source::Mp3Quran(code) => format!("mp3quran {code}"),
                    Source::Media { track, .. } => format!("media {}", track.url),
                    _ => "other".into(),
                };
                (t.surah.number(), source)
            })
            .collect();
        assert_eq!(
            tracks,
            [
                (18, "mp3quran mahmoud-husary/r1".to_owned()),
                (112, "mp3quran mahmoud-husary/r1".to_owned()),
                (113, "mp3quran mahmoud-husary/r1".to_owned()),
                (
                    2,
                    "media https://github.com/example/saleh-catalog-ahmad/releases/download/pilihan-v1/002255.mp3"
                        .to_owned()
                ),
            ]
        );
        assert_eq!(
            built.skipped,
            [("teman-ahmad/mishari-alafasy-r1".to_owned(), None)]
        );
        assert_eq!(built.start, 0);

        // Starting at the missing item plays from the item after it.
        let from_missing = build(profile, true, "en", &rows, 2).unwrap();
        assert_eq!(from_missing.start, 3);
    }
}
