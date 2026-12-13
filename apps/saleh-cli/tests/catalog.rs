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

/// A ustar archive of `files`.
fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, body) in files {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(b"0000644");
        header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(body);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

#[test]
fn installs_a_text_edition_listed_in_a_catalog() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let site = temp.path().join("site");
    fs::create_dir_all(&site).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/saleh-reader/tests/fixtures/translation-a");
    let manifest = fs::read(fixture.join("manifest.json")).unwrap();
    let verses = fs::read(fixture.join("verses.json")).unwrap();
    let package = tar(&[("manifest.json", &manifest), ("verses.json", &verses)]);
    let package_path = temp.path().join("translation-a.tar");
    fs::write(&package_path, &package).unwrap();
    let catalog = serde_json::json!({
        "schema": "saleh.catalog/1",
        "id": "texts",
        "title": {"en": "Texts"},
        "publisher": {"name": "Saleh tests"},
        "sequence": 1,
        "media_hosts": ["example.org"],
        "items": [{
            "kind": "edition",
            "id": "translation-a",
            "type": "translation",
            "language": "id",
            "package": {
                "url": "https://example.org/translation-a.tar",
                "sha256": sha256(&package),
                "manifest_sha256": sha256(&manifest),
                "bytes": package.len(),
            },
            "rights": {"download": "allowed"}
        }]
    });
    fs::write(
        site.join("catalog.json"),
        serde_json::to_vec_pretty(&catalog).unwrap(),
    )
    .unwrap();
    success(cli(&data, &["catalog", "add", path(&site), "--yes"]));

    let offline = cli(&data, &["catalog", "install", "texts/translation-a"]);
    assert_eq!(offline.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&offline.stderr).contains("--package FILE"),
        "{}",
        String::from_utf8_lossy(&offline.stderr)
    );

    let mut damaged = package.clone();
    damaged[600] ^= 1;
    let damaged_path = temp.path().join("damaged.tar");
    fs::write(&damaged_path, &damaged).unwrap();
    let refused = cli(
        &data,
        &[
            "catalog",
            "install",
            "texts/translation-a",
            "--package",
            path(&damaged_path),
        ],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("sha256"));

    let installed = success(cli(
        &data,
        &[
            "catalog",
            "install",
            "texts/translation-a",
            "--package",
            path(&package_path),
        ],
    ));
    assert!(installed.starts_with("Available offline\n"), "{installed}");
    assert!(
        installed.contains("saleh-test/translation-a (revision 1)"),
        "{installed}"
    );
    let editions = success(cli(&data, &["quran", "editions"]));
    assert!(editions.contains("translation-a"), "{editions}");
}

#[test]
fn imports_an_rss_feed_as_an_unverified_catalog() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let feed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feed.xml");

    let result = cli(&data, &["catalog", "import-rss", path(&feed), "--json"]);
    let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
    let added = json(result);
    assert_eq!(added["added"]["id"], "daily-recitation");
    assert_eq!(added["added"]["trust"], "unverified");
    assert_eq!(added["added"]["entries"], 2);
    let skipped = added["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(
        skipped[0]
            .as_str()
            .unwrap()
            .contains("http://insecure.example.org/001.mp3 refused")
    );
    assert!(skipped[1].as_str().unwrap().contains("needs a connection"));
    assert!(
        stderr.contains("Skipped Surah 1 over plain HTTP"),
        "{stderr}"
    );

    let catalog: Value = serde_json::from_slice(
        &fs::read(data.join("imported/daily-recitation/catalog.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalog["media_hosts"],
        serde_json::json!(["media.example.org"])
    );
    assert_eq!(catalog["items"][0]["surah"], 112);
    assert!(catalog["items"][1].get("surah").is_none());

    let shown = json(cli(
        &data,
        &["catalog", "show", "daily-recitation", "--json"],
    ));
    assert_eq!(shown["catalog"]["trust"], "unverified");
    assert_eq!(shown["catalog"]["entries"][0]["kind"], "recording");

    // Importing again updates the same catalog.
    success(cli(&data, &["catalog", "import-rss", path(&feed)]));
    let listed = json(cli(&data, &["catalog", "list", "--json"]));
    assert_eq!(user_catalogs(&listed), ["daily-recitation"]);

    let taken = cli(
        &data,
        &[
            "catalog",
            "import-rss",
            path(&feed),
            "--limit",
            "1",
            "--id",
            "daily-recitation",
        ],
    );
    assert!(taken.status.success());
    let shown = json(cli(
        &data,
        &["catalog", "show", "daily-recitation", "--json"],
    ));
    assert_eq!(shown["catalog"]["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn keeps_my_catalog_and_shares_it_as_a_file() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/saleh-catalog/tests/fixtures/inline"
    );
    let site = temp.path().join("site");
    copy_dir(Path::new(fixture), &site);
    success(cli(&data, &["catalog", "add", path(&site), "--yes"]));

    let empty = success(cli(&data, &["catalog", "mine", "list"]));
    assert!(empty.contains("is empty"), "{empty}");
    let saved = success(cli(
        &data,
        &["catalog", "mine", "save", "contoh-ahmad/husary-murattal"],
    ));
    assert!(saved.contains("as husary-murattal"), "{saved}");
    let again = success(cli(
        &data,
        &["catalog", "mine", "save", "contoh-ahmad/husary-murattal"],
    ));
    assert!(again.contains("already"), "{again}");
    success(cli(
        &data,
        &[
            "catalog",
            "mine",
            "add",
            "mine/husary-murattal",
            "--surahs",
            "18",
            "--title",
            "Jumat",
        ],
    ));
    success(cli(
        &data,
        &["catalog", "mine", "add", "contoh-ahmad/ayat-kursi"],
    ));
    let outside = cli(
        &data,
        &[
            "catalog",
            "mine",
            "add",
            "contoh-ahmad/ahmad-juz-amma",
            "--surahs",
            "2",
        ],
    );
    assert!(!outside.status.success());
    success(cli(
        &data,
        &["catalog", "mine", "read", "18:1-10", "--note", "Jumat"],
    ));
    success(cli(
        &data,
        &["catalog", "mine", "rename", "playlist", "Jumat pagi"],
    ));

    let listed = json(cli(&data, &["catalog", "mine", "list", "--json"]));
    let entries = listed["entries"].as_array().unwrap();
    let ids: Vec<_> = entries.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["husary-murattal", "playlist", "reading-list"]);
    assert_eq!(entries[1]["title"], "Jumat pagi");
    assert_eq!(
        entries[1]["items"],
        serde_json::json!(["mine/husary-murattal surah 18", "contoh-ahmad/ayat-kursi"])
    );
    assert_eq!(entries[2]["items"], serde_json::json!(["18:1-10 (Jumat)"]));
    // My catalog opens like any catalog.
    let shown = json(cli(&data, &["catalog", "show", "mine", "--json"]));
    assert_eq!(shown["catalog"]["entries"].as_array().unwrap().len(), 3);

    success(cli(
        &data,
        &["catalog", "keygen", path(&temp.path().join("keys"))],
    ));
    let file = temp.path().join("share.json");
    let written = success(cli(
        &data,
        &[
            "catalog",
            "export",
            "playlist",
            "-o",
            path(&file),
            "--id",
            "jumat-upik",
            "--title",
            "Jumat Upik",
            "--secret-key",
            path(&temp.path().join("keys/catalog.key")),
        ],
    ));
    assert!(
        written.contains("2 entries") && written.contains("Signed"),
        "{written}"
    );

    // Someone else adds it as a catalog, or merges it into their own.
    let other = temp.path().join("other");
    success(cli(&other, &["catalog", "add", path(&site), "--yes"]));
    let key = fs::read_to_string(temp.path().join("keys/catalog.pub")).unwrap();
    let key = key.lines().last().unwrap();
    let added = json(cli(
        &other,
        &[
            "catalog",
            "add",
            path(&file),
            "--key",
            key,
            "--yes",
            "--json",
        ],
    ));
    assert_eq!(added["added"]["trust"], "signed");
    let imported = success(cli(
        &other,
        &["catalog", "mine", "import", path(&file), "--key", key],
    ));
    assert!(imported.contains("Imported 2 entries"), "{imported}");
    let again = success(cli(
        &other,
        &["catalog", "mine", "import", path(&file), "--key", key],
    ));
    assert!(
        again.contains("Imported 0") && again.contains("Skipped"),
        "{again}"
    );
    let theirs = json(cli(&other, &["catalog", "mine", "list", "--json"]));
    assert_eq!(
        theirs["entries"].as_array().unwrap()[..],
        listed["entries"].as_array().unwrap()[..2]
    );

    // The removed reciter takes its playlist item with it.
    let removed = success(cli(
        &data,
        &["catalog", "mine", "remove", "husary-murattal"],
    ));
    assert!(removed.contains("1 playlist item"), "{removed}");
    success(cli(
        &data,
        &["catalog", "mine", "remove", "playlist", "--item", "1"],
    ));
    let left = json(cli(&data, &["catalog", "mine", "list", "--json"]));
    let ids: Vec<_> = left["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["reading-list"]);
    assert!(!cli(&data, &["catalog", "remove", "mine"]).status.success());
}
