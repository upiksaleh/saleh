//! My catalog: playlists, reading lists and favourite reciters the user
//! saved. The entries live in `catalogs.sqlite3` and are never sent anywhere;
//! `saleh catalog export` writes the chosen ones to a file.

use std::collections::HashSet;
use std::path::Path;

use saleh_catalog::url::HttpsUrl;
use saleh_catalog::{
    Catalog, Collection, CollectionEntry, Entry, Expect, Loaded, Numbering, ProviderSource,
    Recitation, Reciter, Rights, SCHEMA, SurahSet, Text, Timestamp, Trust, VerseList, VerseNote,
    VerseSpan, load_file, load_with, parse_root,
};
use saleh_reader::SurahId;
use serde_json::{Value, json};

use super::rss::slug;
use super::store::{Kind, Record, Store};
use crate::profile::StoreResult;

/// The ID of My catalog. Catalogs with this ID cannot be added.
pub(crate) const ID: &str = "mine";
/// Where new playlist items and reading-list ranges go when no list is named.
pub(crate) const PLAYLIST: &str = "playlist";
pub(crate) const READING_LIST: &str = "reading-list";

/// The catalog list row for My catalog, which is never stored there.
pub(crate) fn record(store: &Store) -> StoreResult<Record> {
    let updated = store.mine_updated()?;
    Ok(Record {
        id: ID.into(),
        source: "catalogs.sqlite3".into(),
        kind: Kind::Mine,
        locations: Vec::new(),
        title: "My catalog".into(),
        trust: Trust::Unverified,
        public_key: None,
        sequence: 0,
        etag: None,
        cached_url: None,
        added_at: 0,
        fetched_at: updated,
    })
}

fn title() -> Value {
    json!({"en": "My catalog", "id": "Katalog saya"})
}

/// The domains the entries' media is served from, for `media_hosts`.
fn hosts(entries: &[Entry]) -> Vec<String> {
    let mut hosts: Vec<String> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Recitation(r) => r.files.as_ref().map(|f| f.base.as_str()),
            Entry::Recording(r) => Some(r.media.url.as_str()),
            Entry::Edition(e) => Some(e.package.url.as_str()),
            _ => None,
        })
        .filter_map(|url| HttpsUrl::parse(url).ok().map(|u| u.host().to_owned()))
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// A `saleh.catalog/1` root holding `entries`.
fn document(
    id: &str,
    title: Value,
    publisher: &str,
    entries: &[Entry],
    sequence: u64,
    updated: i64,
) -> Vec<u8> {
    let root = json!({
        "schema": SCHEMA,
        "id": id,
        "title": title,
        "publisher": {"name": publisher},
        "sequence": sequence,
        "updated": Timestamp::from_unix(updated).as_str(),
        "media_hosts": hosts(entries),
        "items": entries,
    });
    let mut bytes = serde_json::to_vec_pretty(&root).expect("JSON value");
    bytes.push(b'\n');
    bytes
}

/// Check `entries` as one catalog, the way any reader of it would.
fn load(entries: &[Entry], now: i64, updated: i64) -> StoreResult<Loaded> {
    if entries.is_empty() {
        let root = serde_json::from_value(json!({
            "schema": SCHEMA,
            "id": ID,
            "title": title(),
            "publisher": {"name": "Saleh"},
            "sequence": 1,
        }))?;
        return Ok(Loaded {
            catalog: Catalog {
                root,
                entries: Vec::new(),
                entry_sections: Vec::new(),
                skipped: 0,
            },
            trust: Trust::Unverified,
            key_id: None,
            expired: false,
            files: saleh_catalog::Files::default(),
        });
    }
    let bytes = document(ID, title(), "Saleh", entries, 1, updated);
    let expect = Expect {
        now,
        ..Expect::default()
    };
    Ok(load_with(bytes, None, &expect, |_| {
        unreachable!("no sections")
    })?)
}

/// My catalog as a catalog.
pub(crate) fn open(store: &Store, now: i64) -> StoreResult<Loaded> {
    let updated = store.mine_updated()?.unwrap_or(now);
    load(&store.mine()?, now, updated)
}

/// Save `changed` (new or replaced entries) and drop `removed`, after checking
/// that My catalog still reads as a valid catalog.
fn commit(store: &mut Store, changed: &[Entry], removed: &[&str], now: i64) -> StoreResult<()> {
    let mut entries: Vec<Entry> = store
        .mine()?
        .into_iter()
        .filter(|e| !removed.contains(&e.id()))
        .collect();
    for entry in changed {
        match entries.iter_mut().find(|e| e.id() == entry.id()) {
            Some(existing) => *existing = entry.clone(),
            None => entries.push(entry.clone()),
        }
    }
    load(&entries, now, now)?;
    for id in removed {
        store.remove_mine(id)?;
    }
    store.put_mine_all(changed, now)
}

fn same(a: &Entry, b: &Entry) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

/// An ID that is not used yet, based on `wanted`.
fn free_id(entries: &[Entry], wanted: &str) -> String {
    let taken: HashSet<&str> = entries.iter().map(Entry::id).collect();
    let base = if wanted.is_empty() { "entry" } else { wanted };
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| {
            let mut stem = base.to_owned();
            stem.truncate(60);
            format!("{}-{n}", stem.trim_end_matches('-'))
        })
        .find(|id| !taken.contains(id.as_str()))
        .expect("an unused ID")
}

/// What saving changed.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Saved {
    Added(String),
    /// The same entry was already saved under this ID.
    Already(String),
}

fn save(store: &mut Store, entry: Entry, now: i64) -> StoreResult<Saved> {
    let entries = store.mine()?;
    if let Some(existing) = entries.iter().find(|e| {
        let mut renamed = entry.clone();
        set_id(&mut renamed, e.id());
        same(e, &renamed)
    }) {
        return Ok(Saved::Already(existing.id().to_owned()));
    }
    let mut entry = entry;
    let id = free_id(&entries, entry.id());
    set_id(&mut entry, &id);
    commit(store, &[entry], &[], now)?;
    Ok(Saved::Added(id))
}

fn set_id(entry: &mut Entry, id: &str) {
    let slot = match entry {
        Entry::Recitation(e) => &mut e.id,
        Entry::Recording(e) => &mut e.id,
        Entry::Collection(e) => &mut e.id,
        Entry::Verses(e) => &mut e.id,
        Entry::Edition(e) => &mut e.id,
        Entry::Link(e) => &mut e.id,
    };
    id.clone_into(slot);
}

/// Copy an entry of another catalog into My catalog: a reciter becomes a
/// favourite, a collection or reading list is kept as it is. References inside
/// it keep pointing at `catalog`.
pub(crate) fn copy(
    store: &mut Store,
    catalog: &str,
    entry: &Entry,
    now: i64,
) -> StoreResult<Saved> {
    let mut entry = entry.clone();
    match &mut entry {
        Entry::Collection(c) => {
            for item in &mut c.entries {
                if item.catalog.is_none() {
                    item.catalog = Some(catalog.to_owned());
                }
            }
        }
        // Timings are a file beside the source catalog.
        Entry::Recording(r) => r.timings = None,
        Entry::Edition(_) | Entry::Link(_) => {
            return Err(format!(
                "{} is a {}; only reciters, recordings, collections and verse lists can be saved",
                entry.id(),
                entry.kind()
            )
            .into());
        }
        Entry::Recitation(_) | Entry::Verses(_) => {}
    }
    save(store, entry, now)
}

/// Save an MP3Quran recitation as a favourite reciter.
pub(crate) fn favorite(
    store: &mut Store,
    recitation: &saleh_recitation::Recitation,
    language: &str,
    now: i64,
) -> StoreResult<Saved> {
    let surahs = surah_set(&recitation.surahs)?;
    let entry = Entry::Recitation(Recitation {
        id: slug(&recitation.code),
        reciter: Reciter {
            name: Text::new(language, &recitation.reciter.name),
        },
        title: None,
        style: Some(recitation.style.clone()).filter(|s| !s.is_empty()),
        riwayah: None,
        numbering: Numbering::default(),
        surahs,
        source: Some(ProviderSource {
            provider: "mp3quran".into(),
            code: recitation.code.clone(),
        }),
        files: None,
        rights: Rights::default(),
        attribution: None,
    });
    save(store, entry, now)
}

fn surah_set(surahs: &[SurahId]) -> StoreResult<SurahSet> {
    let list: Vec<String> = surahs.iter().map(|s| s.number().to_string()).collect();
    Ok(list.join(",").parse::<SurahSet>()?)
}

/// Where an item or range was added.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Added {
    pub(crate) list: String,
    pub(crate) title: String,
    /// The list was created for this item.
    pub(crate) created: bool,
    /// The item was already in the list.
    pub(crate) already: bool,
}

/// Add `reference` in `catalog` (`None` for My catalog itself) to a playlist.
pub(crate) fn add_to_playlist(
    store: &mut Store,
    list: Option<&str>,
    new_title: &str,
    item: CollectionEntry,
    now: i64,
) -> StoreResult<Added> {
    let list = list.unwrap_or(PLAYLIST);
    let item = CollectionEntry {
        catalog: item.catalog.filter(|c| c != ID),
        ..item
    };
    let entries = store.mine()?;
    let (mut collection, created) = match entries.iter().find(|e| e.id() == list) {
        Some(Entry::Collection(c)) => (c.clone(), false),
        Some(other) => {
            return Err(format!("{list} is a {}, not a playlist", other.kind()).into());
        }
        None => (
            Collection {
                id: valid(list)?,
                title: Text::new("en", new_title),
                description: None,
                entries: Vec::new(),
            },
            true,
        ),
    };
    let title = collection.title.get("en").to_owned();
    let already = collection.entries.iter().any(|e| {
        e.catalog == item.catalog && e.reference == item.reference && e.surahs == item.surahs
    });
    if !already {
        collection.entries.push(item);
        commit(store, &[Entry::Collection(collection)], &[], now)?;
    }
    Ok(Added {
        list: list.to_owned(),
        title,
        created,
        already,
    })
}

/// Add a verse range to a reading list.
pub(crate) fn add_to_reading_list(
    store: &mut Store,
    list: Option<&str>,
    new_title: &str,
    range: VerseSpan,
    note: Option<&str>,
    now: i64,
) -> StoreResult<Added> {
    let list = list.unwrap_or(READING_LIST);
    let entries = store.mine()?;
    let (mut verses, created) = match entries.iter().find(|e| e.id() == list) {
        Some(Entry::Verses(v)) => (v.clone(), false),
        Some(other) => {
            return Err(format!("{list} is a {}, not a reading list", other.kind()).into());
        }
        None => (
            VerseList {
                id: valid(list)?,
                title: Text::new("en", new_title),
                numbering: Numbering::default(),
                entries: Vec::new(),
            },
            true,
        ),
    };
    let title = verses.title.get("en").to_owned();
    let already = verses.entries.iter().any(|e| e.range == range);
    if !already {
        verses.entries.push(VerseNote {
            range,
            note: note.map(|n| Text::new("en", n)),
        });
        commit(store, &[Entry::Verses(verses)], &[], now)?;
    }
    Ok(Added {
        list: list.to_owned(),
        title,
        created,
        already,
    })
}

fn valid(id: &str) -> StoreResult<String> {
    if id == slug(id) && !id.is_empty() {
        Ok(id.to_owned())
    } else {
        Err(format!("{id:?} is not a valid ID: use lowercase letters, digits and hyphens").into())
    }
}

/// What removing an entry took with it.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Removed {
    /// Playlist items that played the removed entry.
    pub(crate) items: usize,
    /// Playlists left empty by that and removed too.
    pub(crate) lists: Vec<String>,
}

/// Remove an entry. Playlist items that play it go too, and a playlist left
/// without items is removed.
pub(crate) fn remove(store: &mut Store, id: &str, now: i64) -> StoreResult<Option<Removed>> {
    let entries = store.mine()?;
    if !entries.iter().any(|e| e.id() == id) {
        return Ok(None);
    }
    let mut removed = Removed::default();
    let mut changed = Vec::new();
    let mut gone = vec![id.to_owned()];
    for entry in &entries {
        if let Entry::Collection(c) = entry {
            if c.id == id {
                continue;
            }
            let kept: Vec<_> = c
                .entries
                .iter()
                .filter(|item| !(item.catalog.is_none() && item.reference == id))
                .cloned()
                .collect();
            if kept.len() == c.entries.len() {
                continue;
            }
            removed.items += c.entries.len() - kept.len();
            if kept.is_empty() {
                removed.lists.push(c.id.clone());
                gone.push(c.id.clone());
            } else {
                changed.push(Entry::Collection(Collection {
                    entries: kept,
                    ..c.clone()
                }));
            }
        }
    }
    let gone: Vec<&str> = gone.iter().map(String::as_str).collect();
    commit(store, &changed, &gone, now)?;
    Ok(Some(removed))
}

/// Remove item `index` (from 0) of a playlist or reading list. The list goes
/// when it was the last item. Returns whether the list itself was removed.
pub(crate) fn remove_item(
    store: &mut Store,
    list: &str,
    index: usize,
    now: i64,
) -> StoreResult<bool> {
    let entries = store.mine()?;
    let missing = || format!("{list} has no item {}", index + 1);
    let entry = match entries.iter().find(|e| e.id() == list) {
        Some(Entry::Collection(c)) => {
            let mut c = c.clone();
            if index >= c.entries.len() {
                return Err(missing().into());
            }
            c.entries.remove(index);
            (!c.entries.is_empty()).then_some(Entry::Collection(c))
        }
        Some(Entry::Verses(v)) => {
            let mut v = v.clone();
            if index >= v.entries.len() {
                return Err(missing().into());
            }
            v.entries.remove(index);
            (!v.entries.is_empty()).then_some(Entry::Verses(v))
        }
        Some(other) => {
            return Err(format!("{list} is a {}, not a list", other.kind()).into());
        }
        None => return Err(format!("My catalog has no {list}").into()),
    };
    match entry {
        Some(entry) => {
            commit(store, &[entry], &[], now)?;
            Ok(false)
        }
        None => {
            remove(store, list, now)?;
            Ok(true)
        }
    }
}

/// Give a playlist or reading list a new title.
pub(crate) fn rename(store: &mut Store, id: &str, title: &str, now: i64) -> StoreResult<()> {
    if title.trim().is_empty() {
        return Err("the title is empty".into());
    }
    let entries = store.mine()?;
    let mut entry = entries
        .into_iter()
        .find(|e| e.id() == id)
        .ok_or_else(|| format!("My catalog has no {id}"))?;
    match &mut entry {
        Entry::Collection(c) => c.title = Text::new("en", title.trim()),
        Entry::Verses(v) => v.title = Text::new("en", title.trim()),
        Entry::Recitation(r) => r.title = Some(Text::new("en", title.trim())),
        Entry::Recording(r) => r.title = Text::new("en", title.trim()),
        Entry::Edition(_) | Entry::Link(_) => {}
    }
    commit(store, &[entry], &[], now)
}

/// The chosen entries, with the entries of My catalog their playlists play,
/// so the file plays on its own. Returns the entries and the IDs added for that.
fn chosen(entries: &[Entry], ids: &[String]) -> StoreResult<(Vec<Entry>, Vec<String>)> {
    let mut wanted: Vec<String> = Vec::new();
    for id in ids {
        if !entries.iter().any(|e| e.id() == id) {
            return Err(format!("My catalog has no {id}; see saleh catalog mine list").into());
        }
        if !wanted.contains(id) {
            wanted.push(id.clone());
        }
    }
    let mut extra = Vec::new();
    for entry in entries {
        if let Entry::Collection(c) = entry {
            if !wanted.contains(&c.id) {
                continue;
            }
            for item in &c.entries {
                if item.catalog.is_none()
                    && !wanted.contains(&item.reference)
                    && !extra.contains(&item.reference)
                {
                    extra.push(item.reference.clone());
                }
            }
        }
    }
    let picked = entries
        .iter()
        .filter(|e| wanted.iter().chain(&extra).any(|id| id == e.id()))
        .cloned()
        .collect();
    Ok((picked, extra))
}

/// How an export file is named and signed.
pub(crate) struct Export<'a> {
    pub(crate) id: &'a str,
    pub(crate) title: &'a str,
    pub(crate) publisher: &'a str,
    /// A minisign secret key and its password, to write `FILE.minisig`.
    pub(crate) secret_key: Option<(&'a str, &'a str)>,
}

/// What was written.
pub(crate) struct Exported {
    pub(crate) entries: usize,
    /// Entries of My catalog added because a chosen playlist plays them.
    pub(crate) included: Vec<String>,
    pub(crate) signed: Option<String>,
}

/// Write the chosen entries as a `saleh.catalog/1` file, without history,
/// positions or anything else from the profile.
pub(crate) fn export(
    store: &Store,
    ids: &[String],
    path: &Path,
    options: &Export<'_>,
    now: i64,
) -> StoreResult<Exported> {
    if ids.is_empty() {
        return Err("choose at least one entry to export".into());
    }
    valid(options.id)?;
    let (entries, included) = chosen(&store.mine()?, ids)?;
    let bytes = document(
        options.id,
        json!({"en": options.title}),
        options.publisher,
        &entries,
        u64::try_from(now).unwrap_or(1).max(1),
        now,
    );
    parse_root(&bytes).and_then(|d| Catalog::assemble(d, Vec::new()))?;
    let signature = options
        .secret_key
        .map(|(key, password)| saleh_catalog::sign::sign_root(&bytes, key, password))
        .transpose()?;
    std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let signed = match signature {
        Some(signature) => {
            let signature_path = format!("{}.minisig", path.display());
            std::fs::write(&signature_path, &signature)
                .map_err(|e| format!("{signature_path}: {e}"))?;
            Some(saleh_catalog::verify::signature_key_id(&signature)?)
        }
        None => None,
    };
    Ok(Exported {
        entries: entries.len(),
        included,
        signed,
    })
}

/// What importing a file did.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Imported {
    pub(crate) added: Vec<String>,
    /// Entries already saved with the same content.
    pub(crate) skipped: Vec<String>,
}

/// Read a `saleh.catalog/1` file into My catalog. Everything is checked
/// before anything is saved: an entry whose ID is taken by different content
/// stops the import.
pub(crate) fn import(
    store: &mut Store,
    path: &Path,
    key: Option<&saleh_catalog::PublicKey>,
    now: i64,
) -> StoreResult<Imported> {
    let expect = Expect {
        key,
        now,
        ..Expect::default()
    };
    let loaded = load_file(path, &expect)?;
    let source = loaded.catalog.root.id.clone();
    let existing = store.mine()?;
    let mut result = Imported::default();
    let mut conflicts = Vec::new();
    let mut changed = Vec::new();
    for entry in &loaded.catalog.entries {
        if matches!(entry, Entry::Edition(_) | Entry::Link(_)) {
            continue;
        }
        let mut entry = entry.clone();
        // References to the file's own entries become references to the
        // copies, which keep their IDs; references to other catalogs stay.
        if let Entry::Collection(c) = &mut entry {
            for item in &mut c.entries {
                if item.catalog.as_deref() == Some(source.as_str()) {
                    item.catalog = None;
                }
            }
        }
        if let Entry::Recording(r) = &mut entry {
            r.timings = None;
        }
        match existing.iter().find(|e| e.id() == entry.id()) {
            Some(saved) if same(saved, &entry) => result.skipped.push(entry.id().to_owned()),
            Some(_) => conflicts.push(entry.id().to_owned()),
            None => {
                result.added.push(entry.id().to_owned());
                changed.push(entry);
            }
        }
    }
    if !conflicts.is_empty() {
        return Err(format!(
            "nothing imported: My catalog already has different entries with the IDs {}; \
             rename or remove them first",
            conflicts.join(", ")
        )
        .into());
    }
    if !changed.is_empty() {
        commit(store, &changed, &[], now)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
