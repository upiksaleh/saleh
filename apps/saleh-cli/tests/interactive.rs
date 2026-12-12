use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn prints_help_without_a_terminal() {
    let output = Command::new(env!("CARGO_BIN_EXE_saleh"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Usage: saleh")
    );
}

#[test]
fn the_interface_language_keeps_script_output_stable() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/saleh-reader/tests/fixtures/edition");
    let read = |language| {
        let result = Command::new(env!("CARGO_BIN_EXE_saleh"))
            .args([
                "--lang",
                language,
                "--offline",
                "quran",
                "read",
                "1",
                "--ayah",
                "2",
                "--json",
                "--edition",
            ])
            .arg(&fixture)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        result.stdout
    };
    assert_eq!(read("en"), read("id"));
}

#[cfg(unix)]
#[test]
fn resumes_a_recording_without_moving_the_open_ayah() {
    run_listening_test(&[]);
}

#[cfg(unix)]
#[test]
fn reads_and_controls_playback_with_mouse_input_in_a_pty() {
    run_listening_test(&["mouse"]);
}

#[cfg(unix)]
#[test]
#[ignore = "requires the live MP3Quran API and mpv"]
fn streams_downloads_and_resumes_from_the_reciter_picker() {
    run_listening_test(&["download"]);
}

#[cfg(unix)]
fn run_listening_test(args: &[&str]) {
    let output = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/listen_pty.py"))
        .arg(env!("CARGO_BIN_EXE_saleh"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
