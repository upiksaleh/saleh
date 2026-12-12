use std::process::Command;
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
