use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use saleh_catalog::Trust;
use saleh_catalog::fetch::Fetcher;
use saleh_catalog::sign::{generate_keypair, sign_root};

use super::store::{Kind, Record};
use super::{Builtin, Catalogs, OTHER_FRESH_SECONDS};

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

const NOW: i64 = 1_797_130_800;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-catalog/tests/fixtures/sharded")
}

/// Serves `routes` on 127.0.0.1 and answers a matching `If-None-Match` with 304.
struct Server {
    base: String,
    routes: Routes,
    requests: Arc<AtomicUsize>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Routes = Arc::default();
        let requests = Arc::new(AtomicUsize::new(0));
        let (r, n) = (routes.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                n.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let mut tagged = false;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    tagged |= header
                        .to_ascii_lowercase()
                        .starts_with("if-none-match: \"v1\"");
                }
                let (status, body) = r
                    .lock()
                    .unwrap()
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, vec![]));
                let (status, body) = if tagged && status == 200 {
                    (304, vec![])
                } else {
                    (status, body)
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self {
            base,
            routes,
            requests,
        }
    }

    fn serve(&self, path: &str, status: u16, body: Vec<u8>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.into(), (status, body));
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

fn catalogs(profile: &Path, fetcher: Fetcher) -> Catalogs {
    Catalogs::open(profile, profile.join("cache"), fetcher, None).unwrap()
}

#[test]
fn adds_and_opens_a_local_catalog() {
    let profile = tempfile::tempdir().unwrap();
    let catalogs = catalogs(profile.path(), Fetcher::offline());
    let preview = catalogs
        .preview(fixtures().to_str().unwrap(), None, NOW)
        .unwrap();
    assert_eq!(preview.record.id, "saleh-sample");
    assert_eq!(preview.record.kind, Kind::File);
    assert_eq!(preview.record.trust, Trust::Unverified);
    assert!(preview.replaces.is_none());
    catalogs.add(&preview).unwrap();
    let opened = catalogs.open_catalog("saleh-sample", false, NOW).unwrap();
    assert!(!opened.loaded.catalog.entries.is_empty());
    assert!(catalogs.remove("saleh-sample").unwrap());
}

#[test]
fn pins_the_key_published_beside_a_catalog_and_refuses_another() {
    let directory = tempfile::tempdir().unwrap();
    for file in ["catalog.json", "mp3quran/id.json"] {
        let target = directory.path().join(file);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(fixtures().join(file), target).unwrap();
    }
    let root_path = directory.path().join("catalog.json");
    let root = std::fs::read(&root_path).unwrap();
    let publish = |public: &str, secret: &str| {
        std::fs::write(directory.path().join("catalog.pub"), public).unwrap();
        std::fs::write(
            directory.path().join("catalog.json.minisig"),
            sign_root(&root, secret, "").unwrap(),
        )
        .unwrap();
    };
    let (public, secret) = generate_keypair("").unwrap();
    publish(&public, &secret);

    let profile = tempfile::tempdir().unwrap();
    let catalogs = catalogs(profile.path(), Fetcher::offline());
    let preview = catalogs
        .preview(root_path.to_str().unwrap(), None, NOW)
        .unwrap();
    assert_eq!(preview.record.trust, Trust::Signed);
    let key = preview.key.as_ref().expect("key found beside the catalog");
    assert_eq!(preview.record.public_key.as_deref(), Some(key.base64()));
    catalogs.add(&preview).unwrap();
    assert!(catalogs.open_catalog("saleh-sample", false, NOW).is_ok());

    let (other_public, other_secret) = generate_keypair("").unwrap();
    publish(&other_public, &other_secret);
    let error = catalogs
        .open_catalog("saleh-sample", false, NOW)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("not the pinned key"), "{error}");
}

#[test]
fn caches_downloads_and_falls_back_to_the_last_valid_copy() {
    let server = Server::start();
    server.serve(
        "/c/catalog.json",
        200,
        std::fs::read(fixtures().join("catalog.json")).unwrap(),
    );
    server.serve(
        "/c/mp3quran/id.json",
        200,
        std::fs::read(fixtures().join("mp3quran/id.json")).unwrap(),
    );
    let url = format!("{}/c/catalog.json", server.base);
    let profile = tempfile::tempdir().unwrap();
    let online = catalogs(profile.path(), Fetcher::new().allow_loopback_http());
    online
        .store
        .put(&Record {
            id: "saleh-sample".into(),
            source: url.clone(),
            kind: Kind::Url,
            locations: vec![url.clone()],
            title: "Sample".into(),
            trust: Trust::Unverified,
            public_key: None,
            sequence: 1,
            etag: None,
            cached_url: None,
            added_at: NOW,
            fetched_at: None,
        })
        .unwrap();

    let first = online.open_catalog("saleh-sample", false, NOW).unwrap();
    assert!(first.warning.is_none());
    let downloaded = server.requests();
    let saved = online.store.get("saleh-sample").unwrap().unwrap();
    assert_eq!(saved.sequence, 412);
    assert_eq!(saved.etag, Some((url.clone(), "\"v1\"".into())));

    online
        .open_catalog("saleh-sample", false, NOW + 60)
        .unwrap();
    assert_eq!(
        server.requests(),
        downloaded,
        "a current copy needs no request"
    );

    let later = NOW + OTHER_FRESH_SECONDS + 1;
    online.open_catalog("saleh-sample", false, later).unwrap();
    assert_eq!(
        server.requests(),
        downloaded + 1,
        "one conditional request answered 304"
    );

    server.serve("/c/catalog.json", 503, Vec::new());
    let fallback = online.open_catalog("saleh-sample", true, later).unwrap();
    assert!(fallback.warning.unwrap().contains("last valid copy"));

    let before = server.requests();
    let offline = catalogs(profile.path(), Fetcher::offline());
    let opened = offline.open_catalog("saleh-sample", true, later).unwrap();
    assert_eq!(opened.loaded.catalog.root.id, "saleh-sample");
    assert_eq!(server.requests(), before, "offline mode makes no request");
}

#[test]
fn refuses_a_local_catalog_older_than_the_one_seen() {
    let profile = tempfile::tempdir().unwrap();
    let catalogs = catalogs(profile.path(), Fetcher::offline());
    let mut preview = catalogs
        .preview(fixtures().to_str().unwrap(), None, NOW)
        .unwrap();
    preview.record.sequence = 500;
    catalogs.add(&preview).unwrap();
    let error = catalogs
        .open_catalog("saleh-sample", false, NOW)
        .err()
        .unwrap();
    assert!(error.to_string().contains("older"), "{error}");
}

#[test]
fn understands_github_shorthand_urls_and_paths() {
    let (kind, urls) = super::locate("gh:upiksaleh/saleh-catalog").unwrap();
    assert_eq!(kind, Kind::Url);
    assert_eq!(urls.len(), 2);
    assert!(super::locate("http://example.org/catalog.json").is_err());
    assert!(super::locate("/no/such/catalog.json").is_err());
    let (kind, paths) = super::locate(fixtures().to_str().unwrap()).unwrap();
    assert_eq!(kind, Kind::File);
    assert!(paths[0].ends_with("catalog.json"));
}

#[test]
fn starts_every_profile_with_the_signed_builtin_catalog() {
    let server = Server::start();
    let root = std::fs::read(fixtures().join("catalog.json")).unwrap();
    let (public, secret) = generate_keypair("").unwrap();
    let (other_public, _) = generate_keypair("").unwrap();
    server.serve("/b/catalog.json", 200, root.clone());
    server.serve(
        "/b/catalog.json.minisig",
        200,
        sign_root(&root, &secret, "").unwrap().into_bytes(),
    );
    server.serve(
        "/b/mp3quran/id.json",
        200,
        std::fs::read(fixtures().join("mp3quran/id.json")).unwrap(),
    );
    let builtin = |key: &str| Builtin {
        id: "saleh-sample".into(),
        key: saleh_catalog::PublicKey::decode(key)
            .unwrap()
            .base64()
            .to_owned(),
        locations: vec![format!("{}/b/catalog.json", server.base)],
    };
    let profile = tempfile::tempdir().unwrap();
    let open = |key: &str| {
        Catalogs::open(
            profile.path(),
            profile.path().join("cache"),
            Fetcher::new().allow_loopback_http(),
            Some(builtin(key)),
        )
        .unwrap()
    };

    let catalogs = open(&public);
    let listed = catalogs.store.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].kind, Kind::Builtin);
    let opened = catalogs.open_catalog("saleh-sample", false, NOW).unwrap();
    assert_eq!(opened.loaded.trust, Trust::Builtin);
    assert!(catalogs.remove("saleh-sample").is_err());

    let changed = open(&other_public);
    let error = changed
        .open_catalog("saleh-sample", true, NOW)
        .err()
        .expect("a root signed by another key must not load");
    assert!(error.to_string().contains("key"), "{error}");
}

#[test]
fn leaves_a_user_catalog_with_the_builtin_id_alone() {
    let profile = tempfile::tempdir().unwrap();
    let plain = catalogs(profile.path(), Fetcher::offline());
    let preview = plain
        .preview(fixtures().to_str().unwrap(), None, NOW)
        .unwrap();
    plain.add(&preview).unwrap();
    let (public, _) = generate_keypair("").unwrap();
    let with_builtin = Catalogs::open(
        profile.path(),
        profile.path().join("cache"),
        Fetcher::offline(),
        Some(Builtin {
            id: "saleh-sample".into(),
            key: saleh_catalog::PublicKey::decode(&public)
                .unwrap()
                .base64()
                .to_owned(),
            locations: vec!["https://example.org/catalog.json".into()],
        }),
    )
    .unwrap();
    let record = with_builtin.store.get("saleh-sample").unwrap().unwrap();
    assert_eq!(record.kind, Kind::File);
}

#[test]
fn the_published_builtin_key_is_a_minisign_public_key() {
    let builtin = Builtin::published().expect("the built-in catalog has a key");
    saleh_catalog::PublicKey::decode(&builtin.key).unwrap();
    assert_eq!(builtin.id, "saleh");
}
