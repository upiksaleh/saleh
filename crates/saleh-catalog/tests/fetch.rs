#![cfg(feature = "fetch")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use saleh_catalog::fetch::{Fetched, Fetcher, Refresh, refresh};
use saleh_catalog::{Cache, Error, Expect, MAX_FILE_BYTES, PublicKey, Trust};

const NOW: i64 = 1_797_130_800;

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path),
    )
    .unwrap()
}

#[derive(Clone)]
struct Route {
    status: u16,
    body: Vec<u8>,
    etag: Option<String>,
    location: Option<String>,
}

fn ok(body: Vec<u8>) -> Route {
    Route {
        status: 200,
        body,
        etag: None,
        location: None,
    }
}

fn status(status: u16) -> Route {
    Route {
        status,
        body: Vec::new(),
        etag: None,
        location: None,
    }
}

/// A one-thread HTTP/1.1 server on 127.0.0.1 that serves fixed routes and
/// answers `If-None-Match` with 304 when the ETag matches.
struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    requests: Arc<AtomicUsize>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Route>>> = Arc::default();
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
                let mut if_none_match = None;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':') {
                        if name.eq_ignore_ascii_case("if-none-match") {
                            if_none_match = Some(value.trim().to_owned());
                        }
                    }
                }
                let route = r.lock().unwrap().get(&path).cloned().unwrap_or(status(404));
                let route = if route.etag.is_some() && route.etag == if_none_match {
                    status(304)
                } else {
                    route
                };
                let mut head = format!(
                    "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    route.status,
                    route.body.len()
                );
                if let Some(etag) = &route.etag {
                    head.push_str(&format!("ETag: {etag}\r\n"));
                }
                if let Some(location) = &route.location {
                    head.push_str(&format!("Location: {location}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&route.body);
            }
        });
        Self {
            base,
            routes,
            requests,
        }
    }

    fn serve(&self, path: &str, route: Route) {
        self.routes.lock().unwrap().insert(path.to_owned(), route);
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Serve the sharded fixture below `dir`, optionally signed.
    fn serve_catalog(&self, dir: &str, signature: Option<String>, etag: Option<&str>) {
        let mut root = ok(fixture("sharded/catalog.json"));
        root.etag = etag.map(str::to_owned);
        self.serve(&format!("{dir}/catalog.json"), root);
        self.serve(
            &format!("{dir}/mp3quran/id.json"),
            ok(fixture("sharded/mp3quran/id.json")),
        );
        if let Some(signature) = signature {
            self.serve(&format!("{dir}/catalog.json.minisig"), ok(signature.into()));
        }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

fn fetcher() -> Fetcher {
    Fetcher::new().allow_loopback_http()
}

fn expect() -> Expect<'static> {
    Expect {
        now: NOW,
        ..Expect::default()
    }
}

fn keypair() -> (minisign::KeyPair, PublicKey) {
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let public = PublicKey::decode(&pair.pk.to_base64()).unwrap();
    (pair, public)
}

fn sign(pair: &minisign::KeyPair, bytes: &[u8]) -> String {
    minisign::sign(Some(&pair.pk), &pair.sk, bytes, None, None)
        .unwrap()
        .into_string()
}

#[test]
fn downloads_a_catalog_with_its_shards_and_etag() {
    let server = Server::start();
    server.serve_catalog("/cat", None, Some("\"v1\""));
    let url = server.url("/cat/catalog.json");
    match refresh(&fetcher(), std::slice::from_ref(&url), None, &expect()).unwrap() {
        Refresh::Updated {
            url: from,
            etag,
            loaded,
        } => {
            assert_eq!(from, url);
            assert_eq!(etag.as_deref(), Some("\"v1\""));
            assert_eq!(loaded.trust, Trust::Unverified);
            assert_eq!(loaded.catalog.root.id, "saleh-sample");
            assert_eq!(loaded.files.shards.len(), 1);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn sends_the_etag_back_and_accepts_not_modified() {
    let server = Server::start();
    server.serve_catalog("/cat", None, Some("\"v1\""));
    let url = server.url("/cat/catalog.json");
    let result = refresh(
        &fetcher(),
        std::slice::from_ref(&url),
        Some((&url, "\"v1\"")),
        &expect(),
    )
    .unwrap();
    assert!(matches!(result, Refresh::NotModified { url: ref u } if *u == url));
    assert_eq!(server.requests(), 1);
}

#[test]
fn reports_a_missing_catalog() {
    let server = Server::start();
    let url = server.url("/nothing/catalog.json");
    let error = refresh(&fetcher(), &[url], None, &expect());
    assert!(matches!(error, Err(Error::NotFound { .. })), "{error:?}");
}

#[test]
fn refuses_files_over_the_size_limit() {
    let server = Server::start();
    server.serve("/big.json", ok(vec![b' '; MAX_FILE_BYTES as usize + 1]));
    let error = fetcher().get(&server.url("/big.json"), None);
    assert!(matches!(error, Err(Error::TooLarge { .. })), "{error:?}");
}

#[test]
fn uses_a_mirror_when_the_primary_cannot_be_reached() {
    let server = Server::start();
    server.serve("/cat/catalog.json", status(503));
    server.serve_catalog("/mirror", None, None);
    let primary = server.url("/cat/catalog.json");
    let mirror = server.url("/mirror/catalog.json");
    match refresh(&fetcher(), &[primary, mirror.clone()], None, &expect()).unwrap() {
        Refresh::Updated { url, .. } => assert_eq!(url, mirror),
        other => panic!("{other:?}"),
    }
}

#[test]
fn stops_at_a_changed_key_instead_of_trying_mirrors() {
    let (pinned_pair, pinned_key) = keypair();
    let (other_pair, _) = keypair();
    let root = fixture("sharded/catalog.json");
    let server = Server::start();
    server.serve_catalog("/cat", Some(sign(&other_pair, &root)), None);
    server.serve_catalog("/mirror", Some(sign(&pinned_pair, &root)), None);
    let locations = [
        server.url("/cat/catalog.json"),
        server.url("/mirror/catalog.json"),
    ];
    let pinned = Expect {
        key: Some(&pinned_key),
        ..expect()
    };
    let error = refresh(&fetcher(), &locations, None, &pinned);
    assert!(matches!(error, Err(Error::KeyChanged { .. })), "{error:?}");

    server.serve_catalog("/cat", Some(sign(&pinned_pair, &root)), None);
    match refresh(&fetcher(), &locations, None, &pinned).unwrap() {
        Refresh::Updated { loaded, .. } => assert_eq!(loaded.trust, Trust::Signed),
        other => panic!("{other:?}"),
    }
}

#[test]
fn follows_redirects_but_not_to_plain_http_elsewhere() {
    let server = Server::start();
    server.serve_catalog("/cat", None, None);
    server.serve(
        "/old.json",
        Route {
            location: Some("/cat/catalog.json".into()),
            ..status(302)
        },
    );
    let fetched = fetcher().get(&server.url("/old.json"), None).unwrap();
    assert!(matches!(fetched, Fetched::Body { .. }));

    server.serve(
        "/away.json",
        Route {
            location: Some("http://example.org/catalog.json".into()),
            ..status(302)
        },
    );
    let error = fetcher().get(&server.url("/away.json"), None);
    assert!(matches!(error, Err(Error::Network { .. })), "{error:?}");
}

#[test]
fn makes_no_request_in_offline_mode() {
    let server = Server::start();
    server.serve_catalog("/cat", None, None);
    let url = server.url("/cat/catalog.json");
    let offline = Fetcher::offline();
    assert!(matches!(
        refresh(&offline, std::slice::from_ref(&url), None, &expect()),
        Err(Error::Offline)
    ));
    assert!(matches!(offline.get(&url, None), Err(Error::Offline)));
    assert_eq!(server.requests(), 0);
}

#[test]
fn caches_the_last_valid_copy() {
    let server = Server::start();
    server.serve_catalog("/cat", None, None);
    let url = server.url("/cat/catalog.json");
    let Refresh::Updated { loaded, .. } =
        refresh(&fetcher(), std::slice::from_ref(&url), None, &expect()).unwrap()
    else {
        panic!("expected a download");
    };
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path());
    assert!(cache.load(&url, &expect()).unwrap().is_none());
    cache.store(&url, &loaded.files).unwrap();

    let after_expiry = Expect {
        now: 1_900_000_000,
        ..Expect::default()
    };
    let cached = cache.load(&url, &after_expiry).unwrap().unwrap();
    assert!(cached.expired);
    assert_eq!(cached.catalog.entries.len(), loaded.catalog.entries.len());

    cache.remove(&url).unwrap();
    assert!(cache.load(&url, &expect()).unwrap().is_none());
}

#[test]
fn refuses_plain_http_by_default() {
    let server = Server::start();
    server.serve_catalog("/cat", None, None);
    let error = Fetcher::new().get(&server.url("/cat/catalog.json"), None);
    assert!(matches!(error, Err(Error::Network { .. })), "{error:?}");
    assert_eq!(server.requests(), 0);
}
