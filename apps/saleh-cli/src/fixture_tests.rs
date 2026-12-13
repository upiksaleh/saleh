use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output, Stdio};

use clap::Parser;
use serde_json::Value;
use tempfile::tempdir;
use ureq::http::{Method, Request, Response, header};
use ureq::middleware::MiddlewareNext;
use ureq::{Body, SendBody};

const CLI_ARGS: &str = "SALEH_TEST_CLI_ARGS";
const RUNNER: &[&str] = &[
    "--exact",
    "fixture_tests::run_cli_with_fixture",
    "--quiet",
    "--nocapture",
];
const MEDIA_URL: &str = "https://server13.mp3quran.net/husr/001.mp3";

pub(super) fn enabled() -> bool {
    std::env::var_os(CLI_ARGS).is_some()
}

pub(super) fn replay(
    request: Request<SendBody>,
    _next: MiddlewareNext<'_>,
) -> Result<Response<Body>, ureq::Error> {
    let uri = request.uri();
    let missing = || io::Error::other(format!("No fixture for {} {uri}", request.method()));
    if request.method() != Method::GET || uri.scheme_str() != Some("https") {
        return Err(missing().into());
    }
    let (content_type, body) = if uri == MEDIA_URL {
        assert_eq!(request.headers()[header::ACCEPT_ENCODING], "identity");
        ("audio/mpeg", crate::download::tests::silence(18))
    } else {
        let path = uri.path_and_query().map(|path| path.as_str());
        if uri.host() != Some("api.mp3quran.net") {
            return Err(missing().into());
        }
        assert_eq!(request.headers()[header::ACCEPT_LANGUAGE], "en");
        let json: &[u8] = match path {
            Some("/v4/reciters?all=true&q=hussary" | "/v4/reciters?all=true&q=husary") => {
                include_bytes!(
                    "../../../crates/saleh-recitation/tests/fixtures/mp3quran-v4/reciters.json"
                )
            }
            Some("/v4/recitations?all=true&reciter=mahmoud-husary") => {
                include_bytes!(
                    "../../../crates/saleh-recitation/tests/fixtures/mp3quran-v4/recitations.json"
                )
            }
            Some("/v4/recitations/mahmoud-husary/r1") => {
                include_bytes!(
                    "../../../crates/saleh-recitation/tests/fixtures/mp3quran-v4/recitation.json"
                )
            }
            Some("/v4/recitations/mahmoud-husary/r1/surahs/1") => {
                include_bytes!(
                    "../../../crates/saleh-recitation/tests/fixtures/mp3quran-v4/surah.json"
                )
            }
            _ => return Err(missing().into()),
        };
        ("application/json", json.to_vec())
    };
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, body.len())
        .body(Body::builder().mime_type(content_type).data(body))?)
}

// Run the regular CLI entry point in a test process with fixture-backed HTTP.
#[test]
fn run_cli_with_fixture() -> ExitCode {
    let Ok(args) = std::env::var(CLI_ARGS) else {
        return ExitCode::SUCCESS;
    };
    let args: Vec<String> = serde_json::from_str(&args).unwrap();
    let options =
        crate::Options::parse_from(std::iter::once("saleh").chain(args.iter().map(String::as_str)));
    crate::run(options)
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn cli(profile: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let path = std::env::var_os("PATH").unwrap();
    let paths = std::iter::once(profile.to_owned()).chain(std::env::split_paths(&path));
    command
        .args(RUNNER)
        .env(CLI_ARGS, serde_json::to_string(args).unwrap())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("SALEH_DATA_DIR", profile)
        .env("XDG_CACHE_HOME", profile.join("cache"));
    command
}

fn install_player(profile: &Path) {
    let player = profile.join("mpv");
    fs::copy(fixture("mpv.py"), &player).unwrap();
    fs::set_permissions(player, fs::Permissions::from_mode(0o700)).unwrap();
}

fn text(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout),
    );
    String::from_utf8(output.stdout).unwrap()
}

fn control(mut command: Command, input: &[u8]) -> String {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    text(child.wait_with_output().unwrap())
}

#[test]
fn discovers_and_streams_a_surah_by_permanent_code() {
    let dir = tempdir().unwrap();
    let profile = dir.path();
    let list = |args: &[&str]| {
        let output = text(cli(profile, args).env("PATH", profile).output().unwrap());
        // The test harness also writes its status to stdout.
        let json = output.lines().find(|line| line.starts_with('{')).unwrap();
        serde_json::from_str::<Value>(json).unwrap()
    };
    let reciters = list(&["quran", "reciters", "hussary", "--json"]);
    assert_eq!(reciters["schema_version"], 1);
    assert_eq!(reciters["reciters"].as_array().unwrap().len(), 2);
    let reciter = reciters["reciters"][0]["code"].as_str().unwrap();
    assert_eq!(reciter, "mahmoud-husary");
    let sets = list(&["quran", "recitations", reciter, "--surah", "1", "--json"]);
    let set = sets["recitations"][0]["code"].as_str().unwrap();
    assert_eq!(set, "mahmoud-husary/r1");

    install_player(profile);
    let out = control(
        cli(
            profile,
            &["quran", "play", "1", "--stream", set, "--ao=null"],
        ),
        b"pause\nseek 3000\nposition\nresume\nquit\n",
    );
    assert!(out.contains("mp3quran/mahmoud-husary/r1/1"), "{out}");
    assert!(
        out.contains("Paused\nPosition: 3125 ms\nPosition: 3125 ms\nPlaying\n"),
        "{out}"
    );
    assert!(profile.join("player-quit").exists());
    assert!(!profile.join("recordings.sqlite3").exists());
    assert!(!profile.join("recordings").exists());
}

#[test]
fn downloads_then_reopens_the_same_recording_in_an_offline_process() {
    let dir = tempdir().unwrap();
    let profile = dir.path();
    let downloaded = text(
        cli(
            profile,
            &[
                "quran",
                "download",
                "1",
                "--recitation",
                "mahmoud-husary/r1",
            ],
        )
        .env("PATH", profile)
        .output()
        .unwrap(),
    );
    assert!(
        downloaded.contains("Available offline: installation 1"),
        "{downloaded}"
    );
    install_player(profile);
    let play = || cli(profile, &["--offline", "quran", "play", "1", "--ao=null"]);
    let first = control(play(), b"pause\nseek 3000\nquit\n");
    assert!(first.contains("Position: 3125 ms"), "{first}");
    fs::remove_file(profile.join("last-seek")).unwrap();
    let second = control(play(), b"position\nquit\n");
    assert!(second.contains("Resumed at 3125 ms"), "{second}");
    assert!(second.contains("Position: 3125 ms"), "{second}");
    assert_eq!(
        fs::read_to_string(profile.join("last-seek")).unwrap(),
        "3.125"
    );
}

#[test]
fn streams_downloads_and_resumes_from_the_reciter_picker() {
    text(
        Command::new("python3")
            .arg(fixture("listen_pty.py"))
            .arg(std::env::current_exe().unwrap())
            .arg("download")
            .args(RUNNER)
            .output()
            .unwrap(),
    );
}

#[test]
fn opens_a_catalog_and_streams_its_entry_from_the_listen_screen() {
    text(
        Command::new("python3")
            .arg(fixture("listen_pty.py"))
            .arg(std::env::current_exe().unwrap())
            .arg("catalog")
            .args(RUNNER)
            .output()
            .unwrap(),
    );
}
