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
fn negotiates_and_restores_terminal_keyboard_enhancement_with_shortcut_fallbacks() {
    run_listening_test(&["keyboard"]);
}

#[cfg(unix)]
#[test]
fn switches_sections_and_themes_and_resumes_playback_from_global_keys() {
    run_listening_test(&["keys"]);
}

#[cfg(unix)]
#[test]
fn moves_and_opens_library_selection_while_and_after_playback_starts() {
    run_listening_test(&["after-playback"]);
}

#[cfg(unix)]
#[test]
fn plays_a_queue_and_keeps_repeat_and_speed_for_the_next_recording() {
    run_listening_test(&["queue"]);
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
