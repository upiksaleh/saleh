use saleh_catalog::{CollectionEntry, Entry, Expect, PublicKey, Trust, VerseSpan, load_file};
use saleh_reader::SurahId;

use super::*;
use crate::catalogs::store::Store;

fn husary() -> saleh_recitation::Recitation {
    saleh_recitation::Recitation {
        code: "mahmoud-husary/r1".into(),
        reciter: saleh_recitation::Reciter {
            code: "mahmoud-husary".into(),
            name: "Mahmoud Khalil Al-Hussary".into(),
        },
        style: "murattal".into(),
        riwayahs: vec!["Hafs".into()],
        surahs: (1..=114).map(|n| SurahId::try_from(n).unwrap()).collect(),
    }
}

fn item(catalog: Option<&str>, reference: &str, surahs: Option<&str>) -> CollectionEntry {
    CollectionEntry {
        catalog: catalog.map(str::to_owned),
        reference: reference.into(),
        surahs: surahs.map(|s| s.parse().unwrap()),
    }
}

fn span(text: &str) -> VerseSpan {
    VerseSpan::try_from(text.to_owned()).unwrap()
}

fn ids(store: &Store) -> Vec<String> {
    store
        .mine()
        .unwrap()
        .iter()
        .map(|e| e.id().to_owned())
        .collect()
}

#[test]
fn saves_reciters_playlists_and_reading_lists_in_the_profile() {
    let profile = tempfile::tempdir().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    assert!(open(&store, 100).unwrap().catalog.entries.is_empty());

    let saved = favorite(&mut store, &husary(), "id", 100).unwrap();
    assert_eq!(saved, Saved::Added("mahmoud-husary-r1".into()));
    assert_eq!(
        favorite(&mut store, &husary(), "id", 101).unwrap(),
        Saved::Already("mahmoud-husary-r1".into())
    );
    let added = add_to_playlist(
        &mut store,
        None,
        "Daftar putar saya",
        item(Some(ID), "mahmoud-husary-r1", Some("18")),
        102,
    )
    .unwrap();
    assert!(added.created && !added.already);
    add_to_playlist(
        &mut store,
        None,
        "unused",
        item(Some("contoh-ahmad"), "ayat-kursi", None),
        103,
    )
    .unwrap();
    let again = add_to_playlist(
        &mut store,
        None,
        "unused",
        item(Some("contoh-ahmad"), "ayat-kursi", None),
        104,
    )
    .unwrap();
    assert!(again.already && !again.created);
    add_to_reading_list(&mut store, None, "Bacaan harian", span("2:255"), None, 105).unwrap();
    add_to_reading_list(&mut store, None, "x", span("18:1-10"), Some("Jumat"), 106).unwrap();

    // Saved for the next session.
    let store = Store::open(profile.path()).unwrap();
    assert_eq!(ids(&store), ["mahmoud-husary-r1", PLAYLIST, READING_LIST]);
    let loaded = open(&store, 200).unwrap();
    let Some(Entry::Collection(playlist)) = loaded.catalog.entry(PLAYLIST) else {
        panic!("playlist");
    };
    assert_eq!(playlist.title.get("id"), "Daftar putar saya");
    // Its own entries are referred to without a catalog ID.
    assert_eq!(playlist.entries[0].catalog, None);
    assert_eq!(playlist.entries[1].catalog.as_deref(), Some("contoh-ahmad"));
    let Some(Entry::Verses(reading)) = loaded.catalog.entry(READING_LIST) else {
        panic!("reading list");
    };
    assert_eq!(reading.entries.len(), 2);
    assert_eq!(reading.entries[1].note.as_ref().unwrap().get("id"), "Jumat");
}

#[test]
fn edits_and_removes_entries_without_leaving_broken_playlists() {
    let profile = tempfile::tempdir().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    favorite(&mut store, &husary(), "id", 1).unwrap();
    add_to_playlist(
        &mut store,
        None,
        "Pagi",
        item(None, "mahmoud-husary-r1", Some("36")),
        2,
    )
    .unwrap();
    add_to_playlist(
        &mut store,
        Some("malam"),
        "Malam",
        item(None, "mahmoud-husary-r1", Some("67")),
        3,
    )
    .unwrap();
    add_to_playlist(
        &mut store,
        Some("malam"),
        "Malam",
        item(Some("saleh"), "minshawi-r1", Some("67")),
        4,
    )
    .unwrap();
    rename(&mut store, "malam", "Sebelum tidur", 5).unwrap();
    let loaded = open(&store, 6).unwrap();
    assert_eq!(
        loaded.catalog.entry("malam").unwrap().title("id"),
        "Sebelum tidur"
    );

    // A playlist cannot point at an entry that is not saved.
    let error = add_to_playlist(&mut store, None, "x", item(None, "missing", None), 7);
    assert!(error.unwrap_err().to_string().contains("missing"));

    let removed = remove(&mut store, "mahmoud-husary-r1", 8).unwrap().unwrap();
    assert_eq!(removed.items, 2);
    assert_eq!(removed.lists, [PLAYLIST]);
    assert_eq!(ids(&store), ["malam"]);
    assert_eq!(remove(&mut store, "mahmoud-husary-r1", 9).unwrap(), None);

    assert!(remove_item(&mut store, "malam", 0, 10).unwrap());
    assert!(ids(&store).is_empty());
    assert!(open(&store, 11).unwrap().catalog.entries.is_empty());
}

#[test]
fn exports_chosen_entries_and_imports_them_again() {
    let profile = tempfile::tempdir().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    favorite(&mut store, &husary(), "id", 1).unwrap();
    add_to_playlist(
        &mut store,
        None,
        "Jumat",
        item(None, "mahmoud-husary-r1", Some("18")),
        2,
    )
    .unwrap();
    add_to_reading_list(&mut store, None, "Hafalan", span("67:1-5"), None, 3).unwrap();

    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("catalog.json");
    let (public, secret) = saleh_catalog::sign::generate_keypair("").unwrap();
    let exported = export(
        &store,
        &[PLAYLIST.to_owned()],
        &path,
        &Export {
            id: "jumat-ahmad",
            title: "Jumat Ahmad",
            publisher: "Ahmad",
            secret_key: Some((&secret, "")),
        },
        1_800_000_000,
    )
    .unwrap();
    // The reciter comes along because the playlist plays it; the reading list does not.
    assert_eq!(exported.entries, 2);
    assert_eq!(exported.included, ["mahmoud-husary-r1"]);
    let key = PublicKey::decode(&public).unwrap();
    assert_eq!(exported.signed, Some(key.key_id()));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("position") && !text.contains("updated_at"));
    let file = load_file(
        &path,
        &Expect {
            key: Some(&key),
            now: 1_800_000_000,
            ..Expect::default()
        },
    )
    .unwrap();
    assert_eq!(file.trust, Trust::Signed);
    assert_eq!(file.catalog.root.id, "jumat-ahmad");
    assert_eq!(file.catalog.entries.len(), 2);

    // Into another profile.
    let other = tempfile::tempdir().unwrap();
    let mut theirs = Store::open(other.path()).unwrap();
    let imported = import(&mut theirs, &path, Some(&key), 1_800_000_001).unwrap();
    assert_eq!(imported.added, ["mahmoud-husary-r1", PLAYLIST]);
    let mine = open(&theirs, 1_800_000_002).unwrap();
    let Some(Entry::Collection(playlist)) = mine.catalog.entry(PLAYLIST) else {
        panic!("playlist");
    };
    assert_eq!(playlist.entries[0].catalog, None);
    assert_eq!(playlist.entries[0].reference, "mahmoud-husary-r1");

    // Again: identical entries are skipped.
    let again = import(&mut theirs, &path, Some(&key), 1_800_000_003).unwrap();
    assert!(again.added.is_empty());
    assert_eq!(again.skipped, ["mahmoud-husary-r1", PLAYLIST]);

    // Different content under a taken ID stops the import and saves nothing.
    rename(&mut theirs, PLAYLIST, "Milik saya", 1_800_000_004).unwrap();
    add_to_reading_list(&mut store, None, "Hafalan", span("67:6"), None, 4).unwrap();
    let both = out.path().join("both.json");
    export(
        &store,
        &[PLAYLIST.to_owned(), READING_LIST.to_owned()],
        &both,
        &Export {
            id: "jumat-ahmad",
            title: "Jumat Ahmad",
            publisher: "Ahmad",
            secret_key: None,
        },
        1_800_000_005,
    )
    .unwrap();
    let error = import(&mut theirs, &both, None, 1_800_000_006).unwrap_err();
    assert!(error.to_string().contains(PLAYLIST), "{error}");
    assert!(
        theirs
            .mine()
            .unwrap()
            .iter()
            .all(|e| e.id() != READING_LIST)
    );
}

#[test]
fn copies_entries_of_other_catalogs_with_their_references() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/saleh-catalog/tests/fixtures/inline/catalog.json"
    );
    let catalog = load_file(
        std::path::Path::new(fixture),
        &Expect {
            now: 1_800_000_000,
            allow_expired: true,
            ..Expect::default()
        },
    )
    .unwrap()
    .catalog;
    let profile = tempfile::tempdir().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let source = &catalog.root.id;
    for entry in &catalog.entries {
        let result = copy(&mut store, source, entry, 1);
        match entry {
            Entry::Edition(_) | Entry::Link(_) => assert!(result.is_err()),
            _ => assert!(matches!(result.unwrap(), Saved::Added(_)), "{}", entry.id()),
        }
    }
    let loaded = open(&store, 2).unwrap();
    for entry in &loaded.catalog.entries {
        if let Entry::Collection(c) = entry {
            assert!(c.entries.iter().all(|i| i.catalog.is_some()), "{}", c.id);
        }
    }
    // The same entry twice is kept once.
    let first = catalog.entries.first().unwrap();
    assert!(matches!(
        copy(&mut store, source, first, 3).unwrap(),
        Saved::Already(_)
    ));
}
