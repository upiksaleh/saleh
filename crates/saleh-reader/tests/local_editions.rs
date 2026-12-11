use std::fs;
use std::path::{Path, PathBuf};

use saleh_reader::{Reader, ReaderError, ReferenceError, SurahId, VerseNumbering, VerseRef};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/edition")
}

#[test]
fn reads_verse_from_local_edition() {
    let reader = Reader::open(fixture()).unwrap();
    let first = SurahId::try_from(1).unwrap();
    let edition = reader.edition();
    let reference = VerseRef::new(edition.numbering, first, 2).unwrap();

    assert_eq!(edition.id, "synthetic-example");
    assert_eq!(edition.revision, "1");
    assert_eq!(edition.attribution.publisher, "Saleh test data");
    assert_eq!(reader.surah(first).unwrap().verses().len(), 7);
    let verse = reader.verse(reference).unwrap();
    assert_eq!(verse.reference(), reference);
    assert_eq!(verse.text(), "نَصٌّ تَجْرِيبِيٌّ 2");
}

#[test]
fn rejects_out_of_range_references() {
    let first = SurahId::try_from(1).unwrap();
    assert!(matches!(
        SurahId::try_from(0),
        Err(ReferenceError::InvalidSurah { number: 0 })
    ));
    assert!(matches!(
        SurahId::try_from(115),
        Err(ReferenceError::InvalidSurah { number: 115 })
    ));
    assert!(matches!(
        VerseRef::new(VerseNumbering::Kufan, first, 8),
        Err(ReferenceError::InvalidAyah {
            ayah: 8,
            last_ayah: 7,
            ..
        })
    ));
}

#[test]
fn reports_surah_outside_edition_coverage() {
    let reader = Reader::open(fixture()).unwrap();
    let second = SurahId::try_from(2).unwrap();
    assert!(
        matches!(reader.surah(second), Err(ReaderError::SurahUnavailable { surah }) if surah == second)
    );
}

#[test]
fn rejects_unsupported_schema_before_opening_verses() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("manifest.json"),
        r#"{"schema_version":2}"#,
    )
    .unwrap();

    assert!(matches!(
        Reader::open(directory.path()),
        Err(ReaderError::UnsupportedSchema { version: 2 })
    ));
}

#[test]
fn rejects_verses_that_do_not_match_the_manifest_digest() {
    let directory = tempfile::tempdir().unwrap();
    fs::copy(
        fixture().join("manifest.json"),
        directory.path().join("manifest.json"),
    )
    .unwrap();
    fs::write(directory.path().join("verses.json"), "[]").unwrap();

    assert!(matches!(
        Reader::open(directory.path()),
        Err(ReaderError::DigestMismatch { .. })
    ));
}

#[test]
fn rejects_duplicate_verse_addresses_even_with_a_matching_digest() {
    let directory = tempfile::tempdir().unwrap();
    let mut verses: Value =
        serde_json::from_slice(&fs::read(fixture().join("verses.json")).unwrap()).unwrap();
    verses[1]["ayah"] = json!(1);
    let payload = serde_json::to_vec(&verses).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(fixture().join("manifest.json")).unwrap()).unwrap();
    manifest["verses_sha256"] = json!(format!("{:x}", Sha256::digest(&payload)));
    fs::write(directory.path().join("verses.json"), payload).unwrap();
    fs::write(
        directory.path().join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();

    assert!(matches!(
        Reader::open(directory.path()),
        Err(ReaderError::UnexpectedVerse {
            ayah: 2,
            found_ayah: 1,
            ..
        })
    ));
}
