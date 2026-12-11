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
