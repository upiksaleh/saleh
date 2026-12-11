#![cfg(unix)]

use std::fs;
use std::io::{BufRead, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::{TempDir, tempdir};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn profile() -> TempDir {
    let dir = tempdir().unwrap();
    let recording = dir.path().join("recordings/1");
    fs::create_dir_all(&recording).unwrap();
    for name in ["audio.wav", "manifest.json"] {
        fs::copy(fixture().join("recording").join(name), recording.join(name)).unwrap();
    }
    dir
}

fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_saleh"));
    cmd.env("SALEH_DATA_DIR", dir)
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .arg("--offline");
    cmd
}

fn play(mut cmd: Command, input: &[u8]) -> Output {
    let mut child = cmd
        .args(["quran", "play", "1", "--ao=null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn text(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn substitute(dir: &Path) -> Command {
    let mpv = dir.join("mpv");
    fs::copy(fixture().join("mpv.py"), &mpv).unwrap();
    fs::set_permissions(mpv, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cmd = cli(dir);
    let path = std::env::var_os("PATH").unwrap();
    let paths = std::iter::once(dir.to_owned()).chain(std::env::split_paths(&path));
    cmd.env("PATH", std::env::join_paths(paths).unwrap());
    cmd
}

#[test]
fn controls_verified_audio_with_an_empty_catalog() {
    let dir = profile();
    let out = text(play(
        substitute(dir.path()),
        b"pause\nseek 3000\nposition\nresume\nquit\n",
    ));
    assert!(out.contains("Synthetic tone"));
    assert!(out.contains("Paused\nPosition: 3125 ms\nPosition: 3125 ms\nPlaying\n"));
    assert!(dir.path().join("player-quit").exists());
}

#[test]
fn reports_failed_seek_and_closes_player() {
    let dir = profile();
    let mut cmd = substitute(dir.path());
    cmd.env("FAIL_SEEK", "1");
    let out = play(cmd, b"seek 3000\n");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("command failed"));
    assert!(dir.path().join("player-quit").exists());
}

#[test]
fn diagnoses_missing_backend_and_damaged_recording() {
    let dir = profile();
    let doctor = text(
        cli(dir.path())
            .env("PATH", dir.path())
            .arg("doctor")
            .output()
            .unwrap(),
    );
    assert!(doctor.contains(dir.path().to_str().unwrap()));
    assert!(doctor.contains("Install mpv"));
    let mut cmd = cli(dir.path());
    cmd.env("PATH", dir.path());
    let out = play(cmd, b"");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Install mpv"));
    let doctor = text(substitute(dir.path()).arg("doctor").output().unwrap());
    assert!(doctor.contains("mpv test player"));
    fs::write(dir.path().join("recordings/1/audio.wav"), b"changed").unwrap();
    let out = play(substitute(dir.path()), b"");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("digest mismatch"));
    assert!(!dir.path().join("player-quit").exists());
}

#[test]
#[ignore = "requires mpv with the null audio output"]
fn seeks_in_a_paused_recording_with_mpv() {
    let dir = profile();
    let mut child = cli(dir.path())
        .args(["quran", "play", "1", "--ao=null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    let mut next = || lines.next().unwrap().unwrap();
    assert!(next().starts_with("Playing surah 1"));
    assert!(next().contains("test signal"));
    assert!(next().starts_with("Commands:"));
    writeln!(input, "pause\nseek 3000").unwrap();
    assert_eq!(next(), "Paused");
    let position = |line: String| {
        line.strip_prefix("Position: ")
            .unwrap()
            .strip_suffix(" ms")
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    let paused = position(next());
    // time-pos reflects the audio output buffer even after an exact seek.
    assert!(paused.abs_diff(3000) < 400, "{paused}");
    std::thread::sleep(std::time::Duration::from_millis(400));
    writeln!(input, "position\nresume").unwrap();
    assert_eq!(position(next()), paused);
    assert_eq!(next(), "Playing");
    std::thread::sleep(std::time::Duration::from_millis(950));
    writeln!(input, "position\nquit").unwrap();
    assert!(position(next()) > paused + 300);
    assert!(child.wait().unwrap().success());
}

#[test]
fn restores_only_the_verified_revision_and_offers_to_restart_its_replacement() {
    let dir = profile();
    let root = dir.path();
    text(play(substitute(root), b"pause\nseek 3000\nquit\n"));
    let restored = text(play(substitute(root), b"quit\n"));
    assert!(restored.contains("Resumed at 3125 ms"));
    assert_eq!(fs::read_to_string(root.join("last-seek")).unwrap(), "3.125");

    let manifest = root.join("recordings/1/manifest.json");
    let audio = root.join("recordings/1/audio.wav");
    let original = fs::read(&audio).unwrap();
    let metadata = fs::read(&manifest).unwrap();
    let mut changed = original.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&audio, &changed).unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&metadata).unwrap();
    use sha2::{Digest, Sha256};
    m["sha256"] = format!("{:x}", Sha256::digest(&changed)).into();
    fs::write(&manifest, serde_json::to_vec(&m).unwrap()).unwrap();
    let out = play(substitute(root), b"");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--from-start"));
    let mut cmd = substitute(root);
    let mut child = cmd
        .args(["quran", "play", "1", "--from-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"quit\n").unwrap();
    assert!(!text(child.wait_with_output().unwrap()).contains("Resumed at"));
    fs::write(audio, original).unwrap();
    fs::write(manifest, metadata).unwrap();
    assert!(text(play(substitute(root), b"quit\n")).contains("Resumed at 3125 ms"));
}

#[test]
#[ignore = "requires the live MP3Quran API and mpv"]
fn downloads_then_reopens_the_same_recording_in_an_offline_process() {
    let dir = tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_saleh"))
        .env("SALEH_DATA_DIR", dir.path())
        .args([
            "quran",
            "download",
            "1",
            "--recitation",
            "mahmoud-husary/r1",
        ])
        .output()
        .unwrap();
    assert!(text(output).contains("Available offline: installation 1"));
    let first = text(play(cli(dir.path()), b"pause\nseek 5000\nquit\n"));
    let position = |line: &str| line.strip_suffix(" ms").unwrap().parse::<u64>().unwrap();
    let saved = position(
        first
            .lines()
            .find_map(|l| l.strip_prefix("Position: "))
            .unwrap(),
    );
    assert!(saved.abs_diff(5000) < 400);
    let second = text(play(cli(dir.path()), b"position\nquit\n"));
    assert!(
        second.contains(&format!("Resumed at {saved} ms")),
        "{second}"
    );
    let actual = position(
        second
            .lines()
            .find_map(|l| l.strip_prefix("Position: "))
            .unwrap(),
    );
    assert!(saved.abs_diff(actual) < 400, "{second}");
}
