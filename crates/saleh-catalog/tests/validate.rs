use std::path::Path;

use saleh_catalog::{Catalog, Entry, Error, Permission, parse_root, parse_shard};
use serde_json::{Value, json};

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path),
    )
    .unwrap()
}

fn inline() -> Value {
    serde_json::from_slice(&fixture("inline/catalog.json")).unwrap()
}

fn problems(value: &Value) -> Vec<String> {
    let bytes = serde_json::to_vec(value).unwrap();
    match parse_root(&bytes).and_then(|doc| Catalog::assemble(doc, Vec::new())) {
        Ok(_) => Vec::new(),
        Err(Error::Invalid(list)) => list.into_iter().map(|p| p.to_string()).collect(),
        Err(other) => vec![other.to_string()],
    }
}

fn assert_rejected(value: &Value, expected: &str) {
    let found = problems(value);
    assert!(
        found.iter().any(|p| p.contains(expected)),
        "expected a problem containing {expected:?}, got {found:?}"
    );
}

fn item<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["items"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|i| i["id"] == id)
        .unwrap()
}

#[test]
fn reads_every_entry_kind_from_an_inline_catalog() {
    let document = parse_root(&fixture("inline/catalog.json")).unwrap();
    let catalog = Catalog::assemble(document, Vec::new()).unwrap();
    let kinds: Vec<_> = catalog.entries.iter().map(Entry::kind).collect();
    assert_eq!(
        kinds,
        [
            "recitation",
            "recitation",
            "recording",
            "collection",
            "verses",
            "edition",
            "link"
        ]
    );
    assert_eq!(catalog.root.title.get("id"), "Tilawah Ustaz Ahmad");
    assert_eq!(
        catalog.entry("husary-murattal").unwrap().title("ar"),
        "محمود خليل الحصري"
    );
    let Some(Entry::Recording(recording)) = catalog.entry("ayat-kursi") else {
        panic!("recording");
    };
    assert_eq!(
        recording.media.sha256, "eff84595821c1ddaf94700076134e3d2ff4381e25a1a6a805eea82c886757043",
        "digests are normalized to lowercase"
    );
    assert_eq!(recording.rights.stream, Permission::Allowed);
}

#[test]
fn skips_and_counts_entries_of_unknown_kinds() {
    let document = parse_root(&fixture("inline/catalog.json")).unwrap();
    assert_eq!(document.skipped, 1);
    assert!(document.items.iter().all(|e| e.id() != "from-the-future"));
}

#[test]
fn reads_a_catalog_split_into_shards() {
    let document = parse_root(&fixture("sharded/catalog.json")).unwrap();
    let section = document.root.sections[0].clone();
    let shard = parse_shard(
        &fixture("sharded/mp3quran/id.json"),
        &document.root,
        &section,
    )
    .unwrap();
    let catalog = Catalog::assemble(document, vec![shard]).unwrap();
    assert_eq!(catalog.entries.len(), 2);
    assert_eq!(catalog.entry_sections[0].as_deref(), Some("mp3quran-id"));
}

#[test]
fn requires_the_schema_name_and_rejects_newer_major_versions() {
    assert!(matches!(
        parse_root(&fixture("broken/newer-schema.json")),
        Err(Error::NewerSchema { .. })
    ));
    let mut value = inline();
    value["schema"] = json!("opds/2");
    assert_rejected(&value, "schema must be saleh.catalog/1");
    value.as_object_mut().unwrap().remove("schema");
    assert_rejected(&value, "schema must be saleh.catalog/1");
}

#[test]
fn requires_root_identity_and_publisher() {
    for (field, expected) in [
        ("id", "missing field `id`"),
        ("publisher", "missing field `publisher`"),
        ("sequence", "missing field `sequence`"),
    ] {
        let mut value = inline();
        value.as_object_mut().unwrap().remove(field);
        assert_rejected(&value, expected);
    }
    let mut value = inline();
    value["id"] = json!("Bad ID");
    assert_rejected(&value, "id must be 1-64 lowercase");
    value["id"] = json!("ok");
    value["publisher"]["name"] = json!("  ");
    assert_rejected(&value, "publisher.name is empty");
}

#[test]
fn requires_unique_entry_ids() {
    let mut value = inline();
    let copy = item(&mut value, "ayat-kursi").clone();
    value["items"].as_array_mut().unwrap().push(copy);
    assert_rejected(&value, "entry ayat-kursi: entry ID is used twice");
    let mut value = inline();
    item(&mut value, "hafalan")["id"] = json!("Hafalan!");
    assert_rejected(&value, "id must be 1-64 lowercase");
}

#[test]
fn removes_terminal_control_characters_from_text() {
    let mut value = inline();
    value["title"]["id"] = json!("Tilawah\u{1b}]52;c;cm0gLXJm\u{7}\u{9b}2J\u{202e}");
    item(&mut value, "ayat-kursi")["title"]["id"] = json!("Ayat\u{1b}[31m Kursi\u{2066}");
    let catalog = Catalog::assemble(
        parse_root(&serde_json::to_vec(&value).unwrap()).unwrap(),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(catalog.root.title.get("id"), "Tilawah]52;c;cm0gLXJm2J");
    assert_eq!(
        catalog.entry("ayat-kursi").unwrap().title("id"),
        "Ayat[31m Kursi"
    );
}

#[test]
fn accepts_only_https_media_on_declared_hosts() {
    let found = {
        let value: Value = serde_json::from_slice(&fixture("broken/foreign-host.json")).unwrap();
        problems(&value)
    };
    assert!(
        found
            .iter()
            .any(|p| p.contains("host evil.example.net is not in media_hosts")),
        "{found:?}"
    );

    for url in [
        "http://github.com/a.mp3",
        "https://user:secret@github.com/a.mp3",
        "https://github.com/a.mp3#t=1",
        "ftp://github.com/a.mp3",
    ] {
        let mut value = inline();
        item(&mut value, "ayat-kursi")["media"]["url"] = json!(url);
        assert_rejected(&value, "media.url");
    }
    let mut value = inline();
    item(&mut value, "ahmad-juz-amma")["files"]["base"] =
        json!("https://cdn.example.org/juz-amma/");
    assert_rejected(
        &value,
        "files.base: host cdn.example.org is not in media_hosts",
    );
    let mut value = inline();
    value["mirrors"] = json!(["http://mirror.example.org/catalog.json"]);
    assert_rejected(&value, "mirrors: URL must use https://");
}

#[test]
fn requires_media_digests() {
    let mut value = inline();
    item(&mut value, "ayat-kursi")["media"]["sha256"] = json!("1234");
    assert_rejected(&value, "media.sha256 must be 64 hexadecimal digits");
    let mut value = inline();
    item(&mut value, "ayat-kursi")["media"]
        .as_object_mut()
        .unwrap()
        .remove("sha256");
    assert_rejected(&value, "missing field `sha256`");
}

#[test]
fn checks_recitation_sources_and_surah_coverage() {
    let mut value = inline();
    item(&mut value, "husary-murattal")["surahs"] = json!("0-114");
    assert_rejected(&value, "surah 0 is out of range");
    let mut value = inline();
    let entry = item(&mut value, "husary-murattal");
    entry["files"] = json!({"base": "https://github.com/x/", "pattern": "{surah}.mp3"});
    assert_rejected(&value, "exactly one of source or files");
    let mut value = inline();
    item(&mut value, "husary-murattal")["source"]["code"] = json!("husary");
    assert_rejected(&value, "RECITER/rNUMBER");
    let mut value = inline();
    item(&mut value, "ahmad-juz-amma")["files"]["pattern"] = json!("../{surah}.mp3");
    assert_rejected(&value, "files.pattern");
    let mut value = inline();
    let files = &mut item(&mut value, "ahmad-juz-amma")["files"];
    files.as_object_mut().unwrap().remove("pattern");
    files["by_surah"] = json!({"78": "a.mp3", "1": "b.mp3"});
    let found = problems(&value);
    assert!(
        found
            .iter()
            .any(|p| p.contains("by_surah: surah 1 is outside 78-114")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|p| p.contains("no file for surah 79")),
        "{found:?}"
    );
}

#[test]
fn checks_verse_ranges() {
    let mut value = inline();
    item(&mut value, "hafalan")["entries"][0]["range"] = json!("2:287");
    assert_rejected(&value, "ayah 2:287 is out of range");
}

#[test]
fn checks_collection_references() {
    let value: Value = serde_json::from_slice(&fixture("broken/bad-collection.json")).unwrap();
    let found = problems(&value);
    assert!(
        found
            .iter()
            .any(|p| p.contains("refers to missing entry missing")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|p| p.contains("reading is a verses, not something to play")),
        "{found:?}"
    );
    let mut value = inline();
    item(&mut value, "jumat")["entries"][0]["surahs"] = json!("18,200");
    assert_rejected(&value, "surah 200 is out of range");
}

#[test]
fn rejects_files_over_the_size_limit() {
    let mut value = inline();
    value["padding"] = json!("x".repeat(9 * 1024 * 1024));
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(matches!(parse_root(&bytes), Err(Error::TooLarge { .. })));
}

#[test]
fn rejects_unsafe_shard_paths_and_bad_section_digests() {
    let mut value: Value = serde_json::from_slice(&fixture("sharded/catalog.json")).unwrap();
    value["sections"][0]["href"] = json!("../../etc/passwd");
    assert_rejected(&value, "href must be a relative path");
    let mut value: Value = serde_json::from_slice(&fixture("sharded/catalog.json")).unwrap();
    value["sections"][0]["sha256"] = json!("nope");
    assert_rejected(&value, "sha256 must be 64 hexadecimal digits");
    let mut value: Value = serde_json::from_slice(&fixture("sharded/catalog.json")).unwrap();
    value["sections"][0]["bytes"] = json!(9 * 1024 * 1024);
    assert_rejected(&value, "bytes must be between 1 and");
}

#[test]
fn rejects_invalid_times() {
    let mut value = inline();
    value["expires"] = json!("next month");
    assert_rejected(&value, "invalid time");
}

#[test]
fn round_trips_through_serialization() {
    let document = parse_root(&fixture("inline/catalog.json")).unwrap();
    let mut value = serde_json::to_value(&document.root).unwrap();
    value["items"] = serde_json::to_value(&document.items).unwrap();
    let again = parse_root(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(again.items.len(), document.items.len());
    assert_eq!(serde_json::to_value(&again.items).unwrap(), value["items"]);
}
