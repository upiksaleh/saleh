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
    assert!(document.get("translation").is_none());
    assert_eq!(document["surah"], 1);
    assert_eq!(document["attribution"]["publisher"], "Saleh test data");
    assert_eq!(
        document["verses"],
        json!([{ "ayah": 2, "text": "نَصٌّ تَجْرِيبِيٌّ 2" }])
    );
}

#[test]
fn includes_the_selected_translation_for_each_requested_verse() {
    let translation = fixture().with_file_name("translation-b");
    let path = translation.to_str().unwrap();
    for (args, ayahs) in [
        (
            vec!["--translation", path, "--json"],
            (1..=7).collect::<Vec<_>>(),
        ),
        (
            vec!["--translation", path, "--ayah", "2", "--json"],
            vec![2],
        ),
    ] {
        let output = read(&fixture(), &args);
        assert!(output.status.success());
        let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(doc["edition_id"], "synthetic-example");
        let metadata = &doc["translation"];
        assert_eq!(metadata["edition_id"], "translation-b");
        assert_eq!(metadata["revision"], "2");
        assert_eq!(metadata["language"], "id");
        assert_eq!(metadata["translator"], "Example translator B");
        assert_eq!(metadata["attribution"]["publisher"], "Example publisher B");
        let expected: Vec<_> = ayahs
            .into_iter()
            .map(|ayah| {
                let mut row = json!({
                    "ayah": ayah, "text": format!("نَصٌّ تَجْرِيبِيٌّ {ayah}"),
                    "translation": format!("Contoh B ayat {ayah}")
                });
                if ayah == 3 {
                    row["translation_footnotes"] = json!("Example note.\nSecond line.");
                }
                row
            })
            .collect();
        assert_eq!(doc["verses"], json!(expected));
    }
    let output = read(&fixture(), &["--translation", path, "--ayah", "2"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("نَصٌّ تَجْرِيبِيٌّ 2\nContoh B ayat 2\n"));
    let annotated = read(&fixture(), &["--translation", path, "--ayah", "3"]);
    assert!(annotated.status.success());
    assert!(
        String::from_utf8(annotated.stdout)
            .unwrap()
            .contains("Contoh B ayat 3\nExample note.\nSecond line.\n")
    );
    for credit in [
        "Saleh test data",
        "translation-b",
        "Example translator B",
        "Example publisher B",
        "Synthetic edition B",
    ] {
        assert!(text.contains(credit));
    }
}

#[test]
fn translation_failure_leaves_stdout_empty() {
    let output = read(
        &fixture(),
        &["--translation", fixture().to_str().unwrap(), "--json"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("translation"));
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
