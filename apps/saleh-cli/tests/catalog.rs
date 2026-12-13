use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::tempdir;

fn cli(data: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_saleh"))
        .env("SALEH_DATA_DIR", data)
        .env("SALEH_CACHE_DIR", data.join("cache"))
        .env("SALEH_CATALOG_KEY_PASSWORD", "")
        .stdin(Stdio::null())
        .arg("--offline")
        .args(args)
        .output()
        .unwrap()
}

fn online(data: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_saleh"))
        .env("SALEH_DATA_DIR", data)
        .env("SALEH_CACHE_DIR", data.join("cache"))
        .stdin(Stdio::null())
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

fn json(result: Output) -> Value {
    serde_json::from_str(&success(result)).unwrap()
}

/// The IDs of the catalogs the user added, without the built-in one.
fn user_catalogs(listed: &Value) -> Vec<&str> {
    listed["catalogs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] != "builtin")
        .map(|c| c["id"].as_str().unwrap())
        .collect()
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn publishes_signs_and_adds_a_local_catalog() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let site = temp.path().join("site");
    fs::create_dir_all(&site).unwrap();

    success(cli(
        &data,
        &[
            "catalog",
            "new",
            path(&site),
            "--id",
            "family",
            "--title",
            "Family picks",
            "--publisher",
            "Upik",
        ],
    ));
    let keys = success(cli(&data, &["catalog", "keygen", path(&site)]));
    assert!(keys.contains("catalog.pub"), "{keys}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(site.join("catalog.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let secret = site.join("catalog.key");
    success(cli(
        &data,
        &[
            "catalog",
            "sign",
            path(&site),
            "--secret-key",
            path(&secret),
        ],
    ));
    let checked = json(cli(&data, &["catalog", "check", path(&site), "--json"]));
    assert_eq!(checked["ok"], true);
    assert_eq!(checked["trust"], "signed");

    let added = json(cli(
        &data,
        &["catalog", "add", path(&site), "--yes", "--json"],
    ));
    assert_eq!(added["added"]["id"], "family");
    assert_eq!(added["added"]["trust"], "signed");

    let listed = json(cli(&data, &["catalog", "list", "--json"]));
    assert_eq!(listed["schema_version"], 1);
    assert_eq!(user_catalogs(&listed), ["family"]);
    let builtin: Vec<_> = listed["catalogs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "builtin")
        .collect();
    assert_eq!(builtin.len(), 1);
    assert_eq!(builtin[0]["id"], "saleh");
    assert_eq!(builtin[0]["trust"], "builtin");

    let shown = json(cli(&data, &["catalog", "show", "family", "--json"]));
    let entries = shown["catalog"]["entries"].as_array().unwrap();
    assert_eq!(entries[0]["id"], "al-fatihah");
    assert_eq!(entries[0]["kind"], "verses");

    success(cli(&data, &["catalog", "remove", "family"]));
    let listed = json(cli(&data, &["catalog", "list", "--json"]));
    assert!(user_catalogs(&listed).is_empty());
}

#[test]
fn refuses_a_catalog_changed_after_signing() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let site = temp.path().join("site");
    fs::create_dir_all(&site).unwrap();
    success(cli(
        &data,
        &[
            "catalog",
            "new",
            path(&site),
            "--id",
            "family",
            "--title",
            "Family",
            "--publisher",
            "Upik",
        ],
    ));
    success(cli(&data, &["catalog", "keygen", path(&site)]));
    let secret = site.join("catalog.key");
    success(cli(
        &data,
        &[
            "catalog",
            "sign",
            path(&site),
            "--secret-key",
            path(&secret),
        ],
    ));
    let root = site.join("catalog.json");
    let text = fs::read_to_string(&root)
        .unwrap()
        .replace("Family", "Changed");
    fs::write(&root, text).unwrap();

    let result = cli(&data, &["catalog", "add", path(&site), "--yes"]);
    assert_eq!(result.status.code(), Some(1));
    let listed = json(cli(&data, &["catalog", "list", "--json"]));
    assert!(user_catalogs(&listed).is_empty());
}

#[test]
fn asks_for_confirmation_before_adding() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let site = temp.path().join("site");
    fs::create_dir_all(&site).unwrap();
    success(cli(
        &data,
        &[
            "catalog",
            "new",
            path(&site),
            "--id",
            "family",
            "--title",
            "Family",
            "--publisher",
            "Upik",
        ],
    ));

    let result = cli(&data, &["catalog", "add", path(&site)]);
    assert_eq!(result.status.code(), Some(2));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains("Trust: unverified"), "{message}");
    assert!(message.contains("--yes"), "{message}");
    let listed = json(cli(&data, &["catalog", "list", "--json"]));
    assert!(user_catalogs(&listed).is_empty());
}

#[test]
fn checks_shard_digests_of_a_published_catalog() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/saleh-catalog/tests/fixtures/sharded");
    let site = temp.path().join("site");
    copy_dir(&fixtures, &site);

    let checked = json(cli(&data, &["catalog", "check", path(&site), "--json"]));
    assert_eq!(checked["ok"], true);
    assert!(!checked["sections"].as_array().unwrap().is_empty());

    let section = checked["sections"][0]["href"].as_str().unwrap().to_owned();
    let shard = site.join(&section);
    let mut bytes = fs::read(&shard).unwrap();
    bytes.push(b' ');
    fs::write(&shard, bytes).unwrap();
    let result = cli(&data, &["catalog", "check", path(&site)]);
    assert_eq!(result.status.code(), Some(1));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains(&section), "{message}");
}

#[test]
fn refreshes_a_local_catalog_and_needs_a_connection_offline() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let site = temp.path().join("site");
    fs::create_dir_all(&site).unwrap();
    success(cli(
        &data,
        &[
            "catalog",
            "new",
            path(&site),
            "--id",
            "family",
            "--title",
            "Family",
            "--publisher",
            "Upik",
        ],
    ));
    success(cli(&data, &["catalog", "add", path(&site), "--yes"]));
    let root = site.join("catalog.json");
    let text = fs::read_to_string(&root)
        .unwrap()
        .replace("\"sequence\": 1", "\"sequence\": 2");
    fs::write(&root, text).unwrap();

    let refreshed = json(online(&data, &["catalog", "refresh", "family", "--json"]));
    assert_eq!(refreshed["catalogs"][0]["id"], "family");
    assert_eq!(refreshed["catalogs"][0]["ok"], true);
    assert_eq!(refreshed["catalogs"][0]["sequence"], 2);

    let result = cli(&data, &["catalog", "refresh"]);
    assert_eq!(result.status.code(), Some(1));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains("--offline"), "{message}");
}

#[test]
fn needs_a_connection_to_play_an_entry() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let result = cli(&data, &["catalog", "play", "family/al-fatihah"]);
    assert_eq!(result.status.code(), Some(1));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains("--offline"), "{message}");
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
