#[cfg(unix)]
use serde_json::Value;
#[cfg(unix)]
use std::io::Write;
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;
use tempfile::tempdir;

#[test]
fn offline_catalog_and_stream_requests_exit_before_opening_a_player() {
    let dir = tempdir().unwrap();
    for args in [
        vec!["reciters", "example", "--json"],
        vec!["recitations", "example"],
        vec!["download", "1", "--recitation", "example/r1"],
        vec!["play", "1", "--stream", "example/r1"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_saleh"))
            .env("PATH", dir.path())
            .env("SALEH_DATA_DIR", dir.path())
            .args(["--offline", "quran"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("network connection"));
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
#[ignore = "requires the live MP3Quran API and mpv"]
fn discovers_and_streams_a_surah_by_permanent_code() {
    let dir = tempdir().unwrap();
    let list = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_saleh"))
            .env("PATH", dir.path())
            .env("SALEH_DATA_DIR", dir.path())
            .arg("quran")
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let reciters = list(&["reciters", "hussary"]);
    let reciter = reciters["reciters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "mahmoud-husary")
        .unwrap();
    let sets = list(&[
        "recitations",
        reciter["code"].as_str().unwrap(),
        "--surah",
        "1",
    ]);
    let set = sets["recitations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "mahmoud-husary/r1")
        .unwrap();
    let mut player = Command::new(env!("CARGO_BIN_EXE_saleh"))
        .env("SALEH_DATA_DIR", dir.path())
        .args([
            "quran",
            "play",
            "1",
            "--stream",
            set["code"].as_str().unwrap(),
            "--ao=null",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    player
        .stdin
        .take()
        .unwrap()
        .write_all(b"pause\nseek 3000\nposition\nresume\nquit\n")
        .unwrap();
    let output = player.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(
        out.contains("mp3quran/mahmoud-husary/r1/1")
            && out.contains("Paused\nPosition:")
            && out.contains(" ms\nPlaying\n"),
        "{out}"
    );
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
