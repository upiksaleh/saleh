use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::tempdir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-reader/tests/fixtures")
}

fn cli(profile: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_saleh"))
        .current_dir(cwd)
        .env("SALEH_DATA_DIR", profile)
        .arg("--offline")
        .args(args)
        .output()
        .unwrap()
}

fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn failure(result: Output, code: i32) -> String {
    assert_eq!(result.status.code(), Some(code));
    assert!(result.stdout.is_empty());
    String::from_utf8(result.stderr).unwrap()
}

#[test]
fn reopens_original_editions_after_reading_another_translation() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let cwd = fixtures();
    success(cli(
        &data,
        &cwd,
        &[
            "bookmark",
            "add",
            "morning",
            "1",
            "--ayah",
            "2",
            "--edition",
            "edition",
            "--translation",
            "translation-a",
        ],
    ));
    let expected = success(cli(
        &data,
        &cwd,
        &[
            "quran",
            "read",
            "1",
            "--ayah",
            "2",
            "--edition",
            "edition",
            "--translation",
            "translation-a",
            "--json",
        ],
    ));
    let other = success(cli(
        &data,
        &cwd,
        &[
            "quran",
            "read",
            "1",
            "--ayah",
            "2",
            "--edition",
            "edition",
            "--translation",
            "translation-b",
            "--json",
        ],
    ));
    assert_ne!(expected, other);
    let reopened = success(cli(
        &data,
        temp.path(),
        &["bookmark", "open", "morning", "--json"],
    ));
    assert_eq!(reopened, expected);
    let listed = success(cli(&data, temp.path(), &["bookmark", "list"]));
    assert!(listed.contains("morning\tkufan 1:2"));
    assert!(listed.contains("translation-a (revision 1)"));
}

#[test]
fn retains_citation_when_an_edition_disappears_or_changes_revision() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let translation = temp.path().join("translation");
    fs::create_dir(&translation).unwrap();
    let source = fixtures().join("translation-a");
    for file in ["manifest.json", "verses.json"] {
        fs::copy(source.join(file), translation.join(file)).unwrap();
    }
    success(cli(
        &data,
        temp.path(),
        &[
            "bookmark",
            "add",
            "saved",
            "1",
            "--ayah",
            "2",
            "--edition",
            fixtures().join("edition").to_str().unwrap(),
            "--translation",
            "translation",
        ],
    ));
    let manifest_path = translation.join("manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    fs::remove_file(&manifest_path).unwrap();
    let args = ["bookmark", "open", "saved", "--json"];
    let check_citation = || {
        let message = failure(cli(&data, temp.path(), &args), 1);
        for text in [
            "kufan 1:2",
            "saleh-test/synthetic-example (revision 1)",
            "saleh-test/translation-a (revision 1)",
        ] {
            assert!(message.contains(text), "{message}");
        }
    };
    check_citation();
    let mut manifest: Value = serde_json::from_slice(&original).unwrap();
    manifest["revision"] = "3".into();
    fs::write(&manifest_path, manifest.to_string()).unwrap();
    check_citation();
    fs::write(&manifest_path, original).unwrap();
    assert!(success(cli(&data, temp.path(), &args)).contains("Contoh A ayat 2"));
}

#[test]
fn saves_an_arabic_only_bookmark_and_preserves_it_on_conflict() {
    let temp = tempdir().unwrap();
    let run = |args: &[&str]| cli(temp.path(), &fixtures(), args);
    let mut add = [
        "bookmark",
        "add",
        "saved",
        "1",
        "--ayah",
        "2",
        "--edition",
        "edition",
    ];
    success(run(&add));
    add[5] = "3";
    assert!(failure(run(&add), 1).contains("already exists"));
    let reopened: Value =
        serde_json::from_str(&success(run(&["bookmark", "open", "saved", "--json"]))).unwrap();
    assert_eq!(reopened["verses"][0]["ayah"], 2);
    assert!(reopened.get("translation").is_none());
}

#[test]
fn rejects_invalid_selections_before_creating_a_bookmark() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let run = |args: &[&str]| cli(&profile, &fixtures(), args);
    failure(
        run(&[
            "bookmark",
            "add",
            "saved",
            "1",
            "--ayah",
            "8",
            "--edition",
            "edition",
        ]),
        2,
    );
    failure(
        run(&[
            "bookmark",
            "add",
            "saved",
            "1",
            "--ayah",
            "2",
            "--edition",
            "edition",
            "--translation",
            "missing",
        ]),
        1,
    );
    assert!(success(run(&["bookmark", "list"])).is_empty());
    assert!(failure(run(&["bookmark", "open", "saved"]), 1).contains("does not exist"));
    assert!(!profile.exists());
}

#[test]
fn refuses_a_newer_bookmark_database_without_changing_it() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("bookmarks.sqlite3");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();
    let output = cli(
        temp.path(),
        &fixtures(),
        &[
            "bookmark",
            "add",
            "saved",
            "1",
            "--ayah",
            "1",
            "--edition",
            "edition",
        ],
    );
    assert!(failure(output, 1).contains("unsupported bookmark database version 2"));
    assert_eq!(fs::read(path).unwrap(), before);
}
