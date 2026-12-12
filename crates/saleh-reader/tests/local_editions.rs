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
fn switching_between_indonesian_editions_preserves_the_verse_reference() {
    let arabic = Reader::open(fixture()).unwrap();
    let surah = SurahId::try_from(1).unwrap();
    let reference = arabic.surah(surah).unwrap().verses()[1].reference();
    for (label, revision) in [("A", "1"), ("B", "2"), ("A", "1")] {
        let id = format!("translation-{}", label.to_lowercase());
        let reader = Reader::open_translation(fixture().with_file_name(&id)).unwrap();
        let edition = reader.edition();
        let verse = reader.verse(reference).unwrap();
        assert_eq!(verse.reference(), reference);
        assert_eq!(verse.text(), format!("Contoh {label} ayat 2"));
        assert_eq!(edition.language, "id");
        assert_eq!(edition.provider, "saleh-test");
        assert_eq!(edition.id, id);
        assert_eq!(edition.revision, revision);
        assert_eq!(
            edition.attribution.publisher,
            format!("Example publisher {label}")
        );
        assert_eq!(
            reader.translator().unwrap(),
            format!("Example translator {label}")
        );
    }
}

#[test]
fn requires_the_requested_edition_kind_and_translator_credit() {
    let translation = fixture().with_file_name("translation-b");
    assert!(matches!(
        Reader::open(&translation),
        Err(ReaderError::InvalidMetadata { field: "kind" })
    ));
    assert!(matches!(
        Reader::open_translation(fixture()),
        Err(ReaderError::InvalidMetadata { field: "kind" })
    ));
    let directory = tempfile::tempdir().unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(translation.join("manifest.json")).unwrap()).unwrap();
    manifest.as_object_mut().unwrap().remove("translator");
    fs::write(directory.path().join("manifest.json"), manifest.to_string()).unwrap();
    assert!(matches!(
        Reader::open_translation(directory.path()),
        Err(ReaderError::InvalidMetadata {
            field: "translator"
        })
    ));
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
        r#"{"schema_version":99}"#,
    )
    .unwrap();

    assert!(matches!(
        Reader::open(directory.path()),
        Err(ReaderError::UnsupportedSchema { version: 99 })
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

#[test]
fn rejects_an_edition_when_the_payload_and_manifest_notices_differ() {
    let source = fixture().with_file_name("translation-b");
    let temp = tempfile::tempdir().unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(source.join("manifest.json")).unwrap()).unwrap();
    manifest["attribution"]["notice"] = json!("A different notice.");
    fs::copy(source.join("verses.json"), temp.path().join("verses.json")).unwrap();
    fs::write(temp.path().join("manifest.json"), manifest.to_string()).unwrap();
    assert!(matches!(
        Reader::open_package(temp.path()),
        Err(ReaderError::InvalidMetadata {
            field: "payload.notice"
        })
    ));
}
