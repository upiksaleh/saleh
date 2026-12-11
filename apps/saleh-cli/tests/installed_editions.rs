use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{Connection, TransactionBehavior};
use saleh_reader::Reader;
use serde_json::Value;
use tempfile::tempdir;

const READ_VERSE: &[&str] = &["quran", "read", "1", "--ayah", "2", "--json"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-reader/tests/fixtures")
}

fn cli(profile: &Path, cwd: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_saleh"));
    command
        .current_dir(cwd)
        .env("SALEH_DATA_DIR", profile)
        .env("XDG_CACHE_HOME", profile.with_file_name("cache"))
        .arg("--offline")
        .args(args);
    command
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

fn failure(output: Output) -> String {
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

fn copy_edition(name: &str, directory: &Path) {
    fs::create_dir(directory).unwrap();
    for file in ["manifest.json", "verses.json"] {
        fs::copy(fixtures().join(name).join(file), directory.join(file)).unwrap();
    }
}

fn edit_manifest(directory: &Path, edit: impl FnOnce(&mut Value)) {
    let path = directory.join("manifest.json");
    let mut manifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    edit(&mut manifest);
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

fn installation_path(profile: &Path, source: &Path) -> PathBuf {
    let reader = Reader::open_package(source).unwrap();
    profile.join("editions").join(reader.manifest_sha256())
}

fn spawn_install(profile: &Path, directory: &Path) -> Child {
    cli(profile, &fixtures(), &["quran", "install"])
        .arg(directory)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn reads_from_the_profile_after_moving_the_source_and_clearing_the_cache() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let source = temp.path().join("source");
    copy_edition("edition", &source);
    let installed = installation_path(&profile, &source);
    let run = |args: &[&str]| cli(&profile, temp.path(), args).output().unwrap();
    assert!(failure(run(READ_VERSE)).contains("saleh quran install DIR"));
    assert!(!profile.exists());
    let expected = success(
        cli(&profile, temp.path(), READ_VERSE)
            .args(["--edition", "source"])
            .output()
            .unwrap(),
    );
    let summary = success(run(&["quran", "install", "source"]));
    assert!(summary.contains("Available offline"));
    assert!(summary.contains("saleh-test/synthetic-example (revision 1)"));
    assert!(summary.contains("surahs 1–1"));
    assert!(summary.contains(&installed.display().to_string()));
    let moved = temp.path().join("moved");
    fs::rename(source, &moved).unwrap();
    fs::remove_dir_all(cache).unwrap();
    let reopened = || cli(&profile, &fixtures(), READ_VERSE).output().unwrap();
    assert_eq!(success(reopened()), expected);

    fs::remove_file(installed.join("verses.json")).unwrap();
    assert!(failure(reopened()).contains("Reinstall this edition"));
    assert!(success(run(&["quran", "editions"])).contains("reinstall required"));
    success(run(&["quran", "install", "moved"]));
    assert_eq!(success(reopened()), expected);
    assert_eq!(success(run(&["quran", "editions"])).lines().count(), 1);
}

#[test]
fn rejects_a_corrupt_update_and_keeps_the_active_edition() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    success(
        spawn_install(&profile, Path::new("edition"))
            .wait_with_output()
            .unwrap(),
    );
    let run = |args: &[&str]| cli(&profile, temp.path(), args).output().unwrap();
    let expected = success(run(READ_VERSE));
    let update = temp.path().join("update");
    copy_edition("edition", &update);
    edit_manifest(&update, |manifest| {
        manifest["revision"] = "2".into();
        manifest["verses_sha256"] = "0".repeat(64).into();
    });
    assert!(failure(run(&["quran", "install", "update"])).contains("SHA-256 digest"));
    assert_eq!(success(run(READ_VERSE)), expected);
    assert_eq!(success(run(&["quran", "editions"])).lines().count(), 1);
}

#[test]
fn selects_installed_editions_and_keeps_bookmarks_on_the_saved_revisions() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let run = |args: &[&str]| cli(&profile, &fixtures(), args).output().unwrap();
    success(run(&["quran", "install", "edition"]));
    success(run(&["quran", "install", "translation-a"]));
    let with_a = success(run(READ_VERSE));
    assert!(with_a.contains("Contoh A ayat 2"));
    success(run(&["bookmark", "add", "morning", "1", "--ayah", "2"]));

    success(run(&["quran", "install", "translation-b"]));
    assert!(success(run(READ_VERSE)).contains("Contoh B ayat 2"));
    for args in [&["--no-translation"][..], &["--edition", "edition"]] {
        let arabic_only = success(
            cli(&profile, &fixtures(), READ_VERSE)
                .args(args)
                .output()
                .unwrap(),
        );
        assert!(
            serde_json::from_str::<Value>(&arabic_only)
                .unwrap()
                .get("translation")
                .is_none()
        );
    }

    let update = temp.path().join("update");
    copy_edition("edition", &update);
    edit_manifest(&update, |manifest| manifest["revision"] = "2".into());
    success(spawn_install(&profile, &update).wait_with_output().unwrap());
    let editions = success(run(&["quran", "editions"]));
    let id = editions
        .lines()
        .find(|line| line.contains("saleh-test/translation-a"))
        .unwrap()
        .split('\t')
        .next()
        .unwrap();
    success(run(&["quran", "use", id]));
    let updated: Value = serde_json::from_str(&success(run(READ_VERSE))).unwrap();
    assert_eq!(updated["revision"], "2");
    assert_eq!(updated["translation"]["edition_id"], "translation-a");

    let reopened = success(
        cli(
            &profile,
            temp.path(),
            &["bookmark", "open", "morning", "--json"],
        )
        .output()
        .unwrap(),
    );
    assert_eq!(reopened, with_a);
}

#[test]
fn installing_the_same_package_in_parallel_registers_it_once() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let first = spawn_install(&profile, Path::new("edition"));
    let second = spawn_install(&profile, Path::new("edition"));
    assert_eq!(
        success(first.wait_with_output().unwrap()),
        success(second.wait_with_output().unwrap()),
    );
    let listed = success(
        cli(&profile, temp.path(), &["quran", "editions"])
            .output()
            .unwrap(),
    );
    assert_eq!(listed.lines().count(), 1);
    assert!(
        success(cli(&profile, temp.path(), READ_VERSE).output().unwrap())
            .contains("synthetic-example")
    );
}

#[test]
fn keeps_the_active_revision_when_an_installer_stops_before_commit() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    success(
        spawn_install(&profile, Path::new("edition"))
            .wait_with_output()
            .unwrap(),
    );
    let run = |args: &[&str]| cli(&profile, temp.path(), args).output().unwrap();
    let expected = success(run(READ_VERSE));
    let update = temp.path().join("update");
    copy_edition("edition", &update);
    edit_manifest(&update, |manifest| manifest["revision"] = "2".into());
    let published = installation_path(&profile, &update);

    let mut db = Connection::open(profile.join("editions.sqlite3")).unwrap();
    let writer = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let mut installer = spawn_install(&profile, &update);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !published.is_dir()
        && Instant::now() < deadline
        && installer.try_wait().unwrap().is_none()
    {
        thread::sleep(Duration::from_millis(10));
    }
    let stopped = installer.kill();
    let output = installer.wait_with_output().unwrap();
    drop(writer);
    assert!(
        published.is_dir(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stopped.unwrap();
    assert_eq!(success(run(READ_VERSE)), expected);
    assert_eq!(success(run(&["quran", "editions"])).lines().count(), 1);

    success(run(&["quran", "install", "update"]));
    let updated: Value = serde_json::from_str(&success(run(READ_VERSE))).unwrap();
    assert_eq!(updated["revision"], "2");
}
