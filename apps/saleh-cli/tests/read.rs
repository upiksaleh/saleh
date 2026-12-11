use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-reader/tests/fixtures/edition")
}

fn read(edition: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_saleh"))
        .args(["--offline", "quran", "read", "1", "--edition"])
        .arg(edition)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn reads_one_verse_offline_with_edition_attribution() {
    let output = read(&fixture(), &["--ayah", "2", "--json"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["numbering"], "kufan");
    assert_eq!(document["edition_id"], "synthetic-example");
    assert_eq!(document["revision"], "1");
    assert_eq!(document["surah"], 1);
    assert_eq!(document["attribution"]["publisher"], "Saleh test data");
    assert_eq!(
        document["verses"],
        json!([{ "ayah": 2, "text": "نَصٌّ تَجْرِيبِيٌّ 2" }])
    );
}

#[test]
fn reads_the_full_surah_in_source_order() {
    let output = read(&fixture(), &["--json"]);
    assert!(output.status.success());
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    let ayahs: Vec<_> = document["verses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|verse| verse["ayah"].as_u64().unwrap())
        .collect();
    assert_eq!(ayahs, (1..=7).collect::<Vec<_>>());
}

#[test]
fn reports_a_missing_edition_on_stderr() {
    let output = read(&fixture().join("missing-edition"), &["--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("manifest.json"));
}

#[test]
fn reports_an_invalid_ayah_as_an_argument_error() {
    let output = read(&fixture(), &["--ayah", "8", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("ayah 1:8 is out of range"));
}
