use std::fs;
use std::path::{Path, PathBuf};

use saleh_catalog::{Expect, load_file, parse_root};
use saleh_catalog_gen::{Fixture, Options, Output, SHARD, build, write};
use serde_json::Value;
use tempfile::tempdir;

/// 2026-12-13T00:00:00Z
const NOW: i64 = 1_797_120_000;
const DAY: i64 = 86_400;

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn fixture() -> Fixture {
    Fixture(here().join("fixtures/mp3quran-v4"))
}

fn options(now: i64, previous: Option<Vec<u8>>) -> Options {
    Options {
        languages: vec!["en".into(), "ar".into(), "id".into()],
        now,
        previous,
        mirrors: vec![
            "https://cdn.jsdelivr.net/gh/upiksaleh/saleh-catalog@main/catalog.json".into(),
        ],
    }
}

fn generate(now: i64, previous: Option<Vec<u8>>) -> Output {
    build(&mut fixture(), &options(now, previous)).unwrap()
}

fn golden(name: &str, bytes: &[u8]) {
    let path = here().join("golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
    }
    let expected = fs::read_to_string(&path).unwrap();
    assert_eq!(std::str::from_utf8(bytes).unwrap(), expected, "{name}");
}

#[test]
fn matches_the_golden_catalog() {
    let output = generate(NOW, None);
    golden("catalog.json", &output.root);
    golden(SHARD, &output.shard);
    assert_eq!(output.sequence, 1);
    assert_eq!(output.entries, 4);
}

#[test]
fn writes_a_catalog_that_saleh_loads() {
    let output = generate(NOW, None);
    let temp = tempdir().unwrap();
    write(&output, temp.path(), NOW).unwrap();
    let expect = Expect {
        now: NOW,
        ..Expect::default()
    };
    let loaded = load_file(&temp.path().join("catalog.json"), &expect).unwrap();
    let ids: Vec<&str> = loaded.catalog.entries.iter().map(|e| e.id()).collect();
    assert_eq!(
        ids,
        [
            "hussain-sheikh-r1",
            "mahmoud-husary-r1",
            "mahmoud-husary-r2",
            "sample-reader-r1"
        ]
    );
}

#[test]
fn removes_the_signature_of_the_previous_root() {
    let output = generate(NOW, None);
    let temp = tempdir().unwrap();
    let signature = temp.path().join("catalog.json.minisig");
    fs::write(&signature, "untrusted comment: old\nRUQ=\n").unwrap();
    write(&output, temp.path(), NOW).unwrap();
    assert!(!signature.exists());
}

#[test]
fn is_deterministic() {
    let a = generate(NOW, None);
    let b = generate(NOW, None);
    assert_eq!(a.root, b.root);
    assert_eq!(a.shard, b.shard);
}

#[test]
fn skips_sets_without_a_code_or_coverage_and_unclear_riwayahs() {
    let output = generate(NOW, None);
    let shard: Value = serde_json::from_slice(&output.shard).unwrap();
    let items = shard["items"].as_array().unwrap();
    let sample = items
        .iter()
        .find(|i| i["id"] == "sample-reader-r1")
        .unwrap();
    assert!(sample.get("riwayah").is_none());
    assert_eq!(sample["surahs"], "112-114");
    assert_eq!(sample["reciter"]["name"]["ar"], "قارئ تجريبي");
    assert!(sample["reciter"]["name"].get("id").is_none());
    assert!(!items.iter().any(|i| i["id"] == "sample-reader-r2"));
}

#[test]
fn keeps_the_previous_root_while_nothing_changes() {
    let first = generate(NOW, None);
    let next = generate(NOW + DAY, Some(first.root.clone()));
    assert!(!next.changed);
    assert_eq!(next.sequence, 1);
    assert_eq!(next.root, first.root);
}

#[test]
fn raises_the_sequence_when_content_changes() {
    let first = generate(NOW, None);
    let mut previous: Value = serde_json::from_slice(&first.root).unwrap();
    previous["sections"][0]["sha256"] = Value::from("0".repeat(64));
    let previous = serde_json::to_vec_pretty(&previous).unwrap();
    let next = generate(NOW + DAY, Some(previous));
    assert!(next.changed);
    assert_eq!(next.sequence, 2);
    let root = parse_root(&next.root).unwrap().root;
    assert_eq!(root.updated.unwrap().unix_seconds(), NOW + DAY);
}

#[test]
fn renews_a_root_close_to_expiry() {
    let first = generate(NOW, None);
    let later = NOW + 24 * DAY;
    let next = generate(later, Some(first.root.clone()));
    assert!(next.changed);
    assert_eq!(next.sequence, 2);
    let root = parse_root(&next.root).unwrap().root;
    assert_eq!(root.expires.unwrap().unix_seconds(), later + 30 * DAY);
}
