//! `saleh catalog ...` commands.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use clap::Subcommand;
use saleh_catalog::source::{Play, SourceError, playlist, resolve};
use saleh_catalog::verify::{sha256_hex, signature_key_id};
use saleh_catalog::{
    Catalog, Entry, Expect, Loaded, Permission, PublicKey, Trust, load_file, parse_root,
};
use saleh_reader::SurahId;
use serde_json::{Value, json};

use super::store::{Kind, Record};
use super::{Catalogs, Opened, Preview, now};
use crate::editions::Library;
use crate::playback;
use crate::tui::Language;

type Outcome = Result<Vec<u8>, (u8, String)>;

#[derive(Subcommand)]
pub(crate) enum CatalogCommand {
    /// List added catalogs.
    List {
        /// Print {"schema_version":1,"catalogs":[{id, title, source, kind, trust, key_id, sequence, locations, fetched_at}]}.
        #[arg(long)]
        json: bool,
    },
    /// Add a catalog from an HTTPS URL, gh:OWNER/REPO[@REF][/PATH], or a local file or folder.
    ///
    /// Shows the publisher, key and trust level and asks for confirmation.
    /// A signed catalog is checked with --key, or with catalog.pub published
    /// beside it, and that key is pinned for later refreshes.
    Add {
        source: String,
        /// The publisher's minisign public key (the base64 line).
        #[arg(long)]
        key: Option<String>,
        /// Add without asking, for scripts.
        #[arg(long)]
        yes: bool,
        /// Replace a catalog with the same ID, for example after a key change.
        #[arg(long)]
        replace: bool,
        /// Print {"schema_version":1,"added":{id, title, source, kind, trust, key_id, sequence, entries}}.
        #[arg(long)]
        json: bool,
    },
    /// Remove an added catalog and its saved copy.
    Remove { id: String },
    /// Download added catalogs again (all of them without an ID).
    Refresh {
        id: Option<String>,
        /// Print {"schema_version":1,"catalogs":[{id, ok, sequence, trust} or {id, ok:false, error}]}.
        #[arg(long)]
        json: bool,
    },
    /// Show the entries of an added catalog.
    Show {
        id: String,
        /// Print {"schema_version":1,"catalog":{id, title, publisher, trust, key_id, sequence, expires, expired, skipped, entries:[{id, kind, title, detail, section, stream}]}}.
        #[arg(long)]
        json: bool,
    },
    /// Validate a local catalog without the network and print shard digests.
    Check {
        path: PathBuf,
        /// Check the signature with this minisign public key.
        #[arg(long)]
        key: Option<String>,
        /// Print {"schema_version":1,"ok":true, id, sequence, trust, key_id, entries, skipped, sections:[{id, href, sha256, bytes, matches}]}.
        #[arg(long)]
        json: bool,
    },
    /// Write a new catalog.json skeleton.
    New {
        path: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        publisher: String,
    },
    /// Create a minisign key pair: catalog.pub to publish, catalog.key to keep secret.
    ///
    /// The secret key is encrypted with SALEH_CATALOG_KEY_PASSWORD when set.
    Keygen { directory: PathBuf },
    /// Sign a catalog root, writing PATH.minisig beside it.
    ///
    /// The password comes from SALEH_CATALOG_KEY_PASSWORD (empty when unset).
    Sign {
        path: PathBuf,
        #[arg(long)]
        secret_key: PathBuf,
    },
    /// Install a text edition listed in a catalog: CATALOG/ENTRY.
    ///
    /// Downloads the package from the catalog's media hosts, checks it against
    /// the catalog's sha256, and installs it like `saleh quran install`.
    Install {
        target: String,
        /// Use this already downloaded package file instead of the network.
        #[arg(long, value_name = "FILE")]
        package: Option<PathBuf>,
    },
    /// Make a local catalog of recordings from an RSS feed (HTTPS URL or file).
    ///
    /// Each item with an HTTPS audio enclosure becomes a recording; other
    /// enclosures are refused. The digest comes from the item's
    /// podcast:integrity tag, or from downloading the audio once. The catalog
    /// is not signed, so it is added as unverified.
    ImportRss {
        source: String,
        /// Catalog ID (default: from the feed title).
        #[arg(long)]
        id: Option<String>,
        /// Import at most this many items, newest first as the feed lists them.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Print {"schema_version":1,"added":{...},"skipped":[...]}.
        #[arg(long)]
        json: bool,
    },
    /// Play an entry: CATALOG/ENTRY. Collections play their entries in order.
    Play {
        target: String,
        #[arg(long)]
        surah: Option<u16>,
        /// mpv audio output, as in quran play.
        #[arg(long)]
        ao: Option<String>,
        #[arg(long)]
        from_start: bool,
    },
    /// My catalog: playlists, reading lists and favourite reciters kept in
    /// this profile and never sent anywhere.
    #[command(subcommand)]
    Mine(MineCommand),
    /// Write chosen entries of My catalog to a saleh.catalog/1 file to share.
    ///
    /// Only the chosen entries are written, with the reciters their playlists
    /// play; no listening history or reading position. Others add the file
    /// with saleh catalog add, or merge it with saleh catalog mine import.
    Export {
        /// Entry IDs from saleh catalog mine list.
        #[arg(required = true)]
        entries: Vec<String>,
        #[arg(long, short)]
        output: PathBuf,
        /// ID of the new catalog.
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "Saleh")]
        publisher: String,
        /// Sign it with this minisign secret key, writing FILE.minisig.
        /// The password comes from SALEH_CATALOG_KEY_PASSWORD.
        #[arg(long)]
        secret_key: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum MineCommand {
    /// List the entries of My catalog.
    List {
        /// Print {"schema_version":1,"entries":[{id, kind, title, detail, items}]}.
        #[arg(long)]
        json: bool,
    },
    /// Save a reciter, recording, collection or reading list of a catalog: CATALOG/ENTRY.
    Save { target: String },
    /// Add a reciter or recording to a playlist: CATALOG/ENTRY.
    ///
    /// The playlist is made when it does not exist yet.
    Add {
        target: String,
        /// Surahs of a reciter to play, such as 18 or 78-114 (default: all).
        #[arg(long)]
        surahs: Option<String>,
        /// Playlist ID (default: playlist).
        #[arg(long)]
        to: Option<String>,
        /// Title of a new playlist.
        #[arg(long)]
        title: Option<String>,
    },
    /// Add a verse range such as 2:255 or 18:1-10 to a reading list.
    Read {
        range: String,
        /// Reading list ID (default: reading-list).
        #[arg(long)]
        to: Option<String>,
        /// Title of a new reading list.
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        note: Option<String>,
    },
    /// Remove an entry, or one item of a playlist or reading list.
    Remove {
        id: String,
        /// The item number shown by saleh catalog mine list.
        #[arg(long)]
        item: Option<usize>,
    },
    /// Give an entry a new title.
    Rename { id: String, title: String },
    /// Merge the entries of a saleh.catalog/1 file into My catalog.
    ///
    /// Everything is checked first. Entries already saved with the same content
    /// are skipped; an ID taken by different content stops the import.
    Import {
        path: PathBuf,
        /// Check the signature with this minisign public key.
        #[arg(long)]
        key: Option<String>,
    },
}

fn fail(error: impl std::fmt::Display) -> (u8, String) {
    (1, error.to_string())
}

fn usage(error: impl std::fmt::Display) -> (u8, String) {
    (2, error.to_string())
}

fn json_doc(value: Value) -> Vec<u8> {
    let mut out = serde_json::to_vec(&value).expect("JSON value");
    out.push(b'\n');
    out
}

pub(crate) fn run(command: CatalogCommand, offline: bool, language: Language) -> Outcome {
    let lang = language.code();
    let open = || Catalogs::for_current_profile(offline).map_err(fail);
    match command {
        CatalogCommand::List { json } => list(&open()?, json),
        CatalogCommand::Add {
            source,
            key,
            yes,
            replace,
            json,
        } => add(&open()?, &source, key.as_deref(), yes, replace, json, lang),
        CatalogCommand::Remove { id } => {
            if open()?.remove(&id).map_err(fail)? {
                Ok(format!("Removed {id}\n").into_bytes())
            } else {
                Err(fail(format!("no catalog {id}; see saleh catalog list")))
            }
        }
        CatalogCommand::Refresh { id, json } => refresh(&open()?, id.as_deref(), json),
        CatalogCommand::Show { id, json } => {
            let catalogs = open()?;
            let opened = catalogs.open_catalog(&id, false, now()).map_err(fail)?;
            warn(&opened);
            Ok(show(&opened, json, lang))
        }
        CatalogCommand::Check { path, key, json } => check(&path, key.as_deref(), json),
        CatalogCommand::New {
            path,
            id,
            title,
            publisher,
        } => new(&path, &id, &title, &publisher),
        CatalogCommand::Keygen { directory } => keygen(&directory),
        CatalogCommand::Sign { path, secret_key } => sign(&path, &secret_key),
        CatalogCommand::Install { target, package } => {
            install(&open()?, &target, package.as_deref(), offline)
        }
        CatalogCommand::ImportRss {
            source,
            id,
            limit,
            json,
        } => import_rss(&open()?, &source, id.as_deref(), limit, json, lang),
        CatalogCommand::Play {
            target,
            surah,
            ao,
            from_start,
        } => play(
            &open()?,
            &target,
            surah,
            ao.as_deref(),
            from_start,
            offline,
            language,
        ),
        CatalogCommand::Mine(command) => mine_command(&mut open()?, command, lang),
        CatalogCommand::Export {
            entries,
            output,
            id,
            title,
            publisher,
            secret_key,
        } => export(
            &open()?,
            &entries,
            &output,
            &id,
            &title,
            &publisher,
            secret_key.as_deref(),
        ),
    }
}

fn warn(opened: &Opened) {
    if let Some(warning) = &opened.warning {
        eprintln!("{warning}");
    }
    if opened.loaded.expired {
        eprintln!(
            "Catalog {} has expired; showing the last valid copy.",
            opened.record.id
        );
    }
}

fn trust_label(trust: Trust, key_id: Option<&str>) -> String {
    match (trust, key_id) {
        (Trust::Builtin, Some(id)) => format!("built in (key {id})"),
        (Trust::Signed, Some(id)) => format!("signed (key {id})"),
        (Trust::Unverified, _) => "unverified (not signed)".into(),
        (trust, None) => trust.to_string(),
    }
}

fn record_key_id(record: &Record) -> Option<String> {
    record
        .public_key
        .as_deref()
        .and_then(|k| PublicKey::decode(k).ok())
        .map(|k| k.key_id())
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Builtin => "builtin",
        Kind::Url => "url",
        Kind::File => "file",
        Kind::Mine => "mine",
    }
}

fn list(catalogs: &Catalogs, json: bool) -> Outcome {
    let records = catalogs.store.list().map_err(fail)?;
    if json {
        let rows: Vec<Value> = records
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "title": r.title,
                    "source": r.source,
                    "kind": kind_name(r.kind),
                    "trust": r.trust.as_str(),
                    "key_id": record_key_id(r),
                    "sequence": r.sequence,
                    "locations": r.locations,
                    "fetched_at": r.fetched_at,
                })
            })
            .collect();
        return Ok(json_doc(json!({"schema_version": 1, "catalogs": rows})));
    }
    if records.is_empty() {
        return Ok(
            b"No catalogs yet. Add one with saleh catalog add URL, gh:OWNER/REPO or a path.\n"
                .to_vec(),
        );
    }
    let mut out = String::new();
    for r in &records {
        let _ = writeln!(
            out,
            "{}  {}  {}  {}",
            r.id,
            r.title,
            trust_label(r.trust, record_key_id(r).as_deref()),
            r.source
        );
    }
    Ok(out.into_bytes())
}

struct Summary {
    kinds: Vec<(&'static str, usize)>,
    stream: [usize; 3],
}

fn summarize(catalog: &Catalog) -> Summary {
    let mut kinds: Vec<(&'static str, usize)> = Vec::new();
    let mut stream = [0; 3];
    for entry in &catalog.entries {
        match kinds.iter_mut().find(|(k, _)| *k == entry.kind()) {
            Some((_, n)) => *n += 1,
            None => kinds.push((entry.kind(), 1)),
        }
        let rights = match entry {
            Entry::Recitation(e) => Some(e.rights),
            Entry::Recording(e) => Some(e.rights),
            _ => None,
        };
        if let Some(rights) = rights {
            stream[match rights.stream {
                Permission::Allowed => 0,
                Permission::Unknown => 1,
                Permission::Forbidden => 2,
            }] += 1;
        }
    }
    Summary { kinds, stream }
}

fn describe(preview: &Preview, lang: &str) -> String {
    let record = &preview.record;
    let loaded = &preview.loaded;
    let root = &loaded.catalog.root;
    let summary = summarize(&loaded.catalog);
    let mut out = String::new();
    let _ = writeln!(out, "Catalog: {} ({})", root.title.get(lang), root.id);
    let _ = writeln!(
        out,
        "Publisher: {}{}",
        root.publisher.name,
        root.publisher
            .url
            .as_deref()
            .map(|u| format!(" <{u}>"))
            .unwrap_or_default()
    );
    let _ = writeln!(out, "Source: {}", record.source);
    let location = record.cached_url.as_deref().unwrap_or(&record.locations[0]);
    let _ = writeln!(out, "Location: {location}");
    let _ = writeln!(
        out,
        "Trust: {}",
        trust_label(loaded.trust, loaded.key_id.as_deref())
    );
    if let Some(key) = &preview.key {
        let _ = writeln!(
            out,
            "Key: {} (found beside the catalog; compare it with the key the publisher shares)",
            key.base64()
        );
    }
    let hosts = if root.media_hosts.is_empty() {
        "none".to_owned()
    } else {
        root.media_hosts.join(", ")
    };
    let _ = writeln!(out, "Media hosts: {hosts}");
    let kinds: Vec<String> = summary
        .kinds
        .iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect();
    let _ = writeln!(
        out,
        "Entries: {} ({}){}",
        loaded.catalog.entries.len(),
        kinds.join(", "),
        if loaded.catalog.skipped > 0 {
            format!(", {} of unknown kinds skipped", loaded.catalog.skipped)
        } else {
            String::new()
        }
    );
    let [allowed, unknown, forbidden] = summary.stream;
    let _ = writeln!(
        out,
        "Streaming: {allowed} allowed, {unknown} not verified, {forbidden} forbidden"
    );
    if let Some(old) = &preview.replaces {
        let _ = writeln!(
            out,
            "Replaces: {} from {} ({})",
            old.id,
            old.source,
            trust_label(old.trust, record_key_id(old).as_deref())
        );
    }
    out
}

fn confirm(question: &str) -> io::Result<bool> {
    let mut err = io::stderr().lock();
    write!(err, "{question} [y/N] ")?;
    err.flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "Yes"))
}

fn add(
    catalogs: &Catalogs,
    source: &str,
    key: Option<&str>,
    yes: bool,
    replace: bool,
    json: bool,
    lang: &str,
) -> Outcome {
    if catalogs.is_offline() && !Path::new(source).exists() {
        return Err(fail(
            "adding a catalog from the network needs a connection; run without --offline",
        ));
    }
    let preview = catalogs.preview(source, key, now()).map_err(fail)?;
    if let Some(old) = &preview.replaces {
        if !replace {
            return Err(fail(format!(
                "catalog {} is already added from {}; use --replace to replace it",
                old.id, old.source
            )));
        }
    }
    let text = describe(&preview, lang);
    if !yes {
        if !io::stdin().is_terminal() {
            return Err(usage(format!(
                "{text}Confirm with --yes to add this catalog without a terminal."
            )));
        }
        eprint!("{text}");
        if !confirm("Add this catalog?").map_err(fail)? {
            return Err(fail("Not added."));
        }
    }
    catalogs.add(&preview).map_err(fail)?;
    let record = &preview.record;
    if json {
        return Ok(json_doc(json!({
            "schema_version": 1,
            "added": {
                "id": record.id,
                "title": record.title,
                "source": record.source,
                "kind": kind_name(record.kind),
                "trust": record.trust.as_str(),
                "key_id": preview.loaded.key_id,
                "sequence": record.sequence,
                "entries": preview.loaded.catalog.entries.len(),
            }
        })));
    }
    let mut out = if yes { text } else { String::new() };
    let _ = writeln!(out, "Added {}", record.id);
    Ok(out.into_bytes())
}

fn refresh(catalogs: &Catalogs, id: Option<&str>, json: bool) -> Outcome {
    if catalogs.is_offline() {
        return Err(fail(
            "refreshing catalogs needs a connection; run without --offline",
        ));
    }
    let ids: Vec<String> = match id {
        Some(id) => vec![id.to_owned()],
        None => catalogs
            .store
            .list()
            .map_err(fail)?
            .into_iter()
            .map(|r| r.id)
            .collect(),
    };
    let mut rows = Vec::new();
    let mut text = String::new();
    let mut failed = false;
    for id in &ids {
        match catalogs.open_catalog(id, true, now()) {
            Ok(opened) if opened.warning.is_none() => {
                let root = &opened.loaded.catalog.root;
                let _ = writeln!(
                    text,
                    "{id}: sequence {}, {} entries, {}",
                    root.sequence,
                    opened.loaded.catalog.entries.len(),
                    trust_label(opened.loaded.trust, opened.loaded.key_id.as_deref())
                );
                rows.push(json!({"id": id, "ok": true, "sequence": root.sequence,
                    "trust": opened.loaded.trust.as_str()}));
            }
            Ok(opened) => {
                failed = true;
                let warning = opened.warning.unwrap_or_default();
                eprintln!("{warning}");
                rows.push(json!({"id": id, "ok": false, "error": warning}));
            }
            Err(error) => {
                failed = true;
                eprintln!("{id}: {error}");
                rows.push(json!({"id": id, "ok": false, "error": error.to_string()}));
            }
        }
    }
    let out = if json {
        json_doc(json!({"schema_version": 1, "catalogs": rows}))
    } else {
        text.into_bytes()
    };
    if failed {
        io::stdout().lock().write_all(&out).map_err(fail)?;
        return Err((1, String::new()));
    }
    Ok(out)
}

fn detail(entry: &Entry, lang: &str) -> String {
    match entry {
        Entry::Recitation(e) => {
            let via = match (&e.source, &e.files) {
                (Some(s), _) => s.provider.clone(),
                (None, Some(_)) => "files".into(),
                _ => String::new(),
            };
            format!("{} · surahs {} · {via}", e.reciter.name.get(lang), e.surahs)
        }
        Entry::Recording(e) => match (e.verses, e.surah) {
            (Some(v), _) => format!("verses {v}"),
            (None, Some(s)) => format!("surah {s}"),
            _ => String::new(),
        },
        Entry::Collection(e) => format!("{} items", e.entries.len()),
        Entry::Verses(e) => {
            let ranges: Vec<String> = e.entries.iter().map(|v| v.range.to_string()).collect();
            ranges.join(", ")
        }
        Entry::Edition(e) => format!("{} · {}", e.edition_type, e.language),
        Entry::Link(e) => e.url.clone(),
    }
}

fn stream_permission(entry: &Entry) -> Option<Permission> {
    match entry {
        Entry::Recitation(e) => Some(e.rights.stream),
        Entry::Recording(e) => Some(e.rights.stream),
        _ => None,
    }
}

fn show(opened: &Opened, json: bool, lang: &str) -> Vec<u8> {
    let loaded: &Loaded = &opened.loaded;
    let catalog = &loaded.catalog;
    let root = &catalog.root;
    if json {
        let entries: Vec<Value> = catalog
            .entries
            .iter()
            .zip(&catalog.entry_sections)
            .map(|(entry, section)| {
                json!({
                    "id": entry.id(),
                    "kind": entry.kind(),
                    "title": entry.title(lang),
                    "detail": detail(entry, lang),
                    "section": section,
                    "stream": stream_permission(entry).map(Permission::as_str),
                })
            })
            .collect();
        return json_doc(json!({
            "schema_version": 1,
            "catalog": {
                "id": root.id,
                "title": root.title.get(lang),
                "publisher": root.publisher.name,
                "trust": loaded.trust.as_str(),
                "key_id": loaded.key_id,
                "sequence": root.sequence,
                "expires": root.expires.as_ref().map(|e| e.as_str()),
                "expired": loaded.expired,
                "skipped": catalog.skipped,
                "entries": entries,
            }
        }));
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} ({}) · {} · {}",
        root.title.get(lang),
        root.id,
        root.publisher.name,
        trust_label(loaded.trust, loaded.key_id.as_deref())
    );
    for entry in &catalog.entries {
        let label = match stream_permission(entry) {
            Some(Permission::Unknown) => "  (permission not verified)",
            Some(Permission::Forbidden) => "  (streaming not allowed)",
            _ => "",
        };
        let _ = writeln!(
            out,
            "{}/{}  {}  {}  {}{label}",
            root.id,
            entry.id(),
            entry.kind(),
            entry.title(lang),
            detail(entry, lang)
        );
    }
    out.into_bytes()
}

fn check(path: &Path, key: Option<&str>, json: bool) -> Outcome {
    let path = if path.is_dir() {
        path.join("catalog.json")
    } else {
        path.to_owned()
    };
    let root_bytes = fs::read(&path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    let document = parse_root(&root_bytes).map_err(fail)?;
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut sections = Vec::new();
    let mut mismatched = Vec::new();
    for section in &document.root.sections {
        let file = directory.join(&section.href);
        let bytes = fs::read(&file).map_err(|e| fail(format!("{}: {e}", file.display())))?;
        let sha256 = sha256_hex(&bytes);
        let matches = sha256 == section.sha256 && bytes.len() as u64 == section.bytes;
        if !matches {
            mismatched.push(format!(
                "section {} ({}): the root says sha256 {} bytes {}, the file has sha256 {sha256} bytes {}",
                section.id,
                section.href,
                section.sha256,
                section.bytes,
                bytes.len()
            ));
        }
        sections.push(
            json!({"id": section.id, "href": section.href, "sha256": sha256,
            "bytes": bytes.len(), "matches": matches}),
        );
    }
    if !mismatched.is_empty() {
        return Err(fail(mismatched.join("\n")));
    }
    let signature = fs::read_to_string(format!("{}.minisig", path.display())).ok();
    let given = key.map(PublicKey::decode).transpose().map_err(fail)?;
    let beside = || {
        fs::read_to_string(directory.join("catalog.pub"))
            .ok()
            .and_then(|t| PublicKey::decode(&t).ok())
    };
    let key = match (&given, &signature) {
        (Some(_), _) => given,
        (None, Some(sig)) => {
            beside().filter(|k| signature_key_id(sig).is_ok_and(|id| id == k.key_id()))
        }
        (None, None) => None,
    };
    let expect = Expect {
        key: key.as_ref(),
        now: now(),
        ..Expect::default()
    };
    let loaded = load_file(&path, &expect).map_err(fail)?;
    let catalog = &loaded.catalog;
    let unchecked = signature
        .as_deref()
        .filter(|_| key.is_none())
        .and_then(|s| signature_key_id(s).ok());
    if json {
        return Ok(json_doc(json!({
            "schema_version": 1,
            "ok": true,
            "id": catalog.root.id,
            "sequence": catalog.root.sequence,
            "trust": loaded.trust.as_str(),
            "key_id": loaded.key_id,
            "entries": catalog.entries.len(),
            "skipped": catalog.skipped,
            "sections": sections,
        })));
    }
    let mut out = format!(
        "OK {}: sequence {}, {} entries in {} sections, {}\n",
        catalog.root.id,
        catalog.root.sequence,
        catalog.entries.len(),
        catalog.root.sections.len(),
        trust_label(loaded.trust, loaded.key_id.as_deref())
    );
    if catalog.skipped > 0 {
        let _ = writeln!(out, "{} entries of unknown kinds skipped", catalog.skipped);
    }
    let _ = unchecked;
    Ok(out.into_bytes())
}

fn new(path: &Path, id: &str, title: &str, publisher: &str) -> Outcome {
    let path = if path.is_dir() {
        path.join("catalog.json")
    } else {
        path.to_owned()
    };
    if path.exists() {
        return Err(fail(format!("{} already exists", path.display())));
    }
    let skeleton = json!({
        "schema": saleh_catalog::SCHEMA,
        "id": id,
        "title": {"en": title},
        "publisher": {"name": publisher},
        "sequence": 1,
        "updated": saleh_catalog::Timestamp::from_unix(now()).as_str(),
        "media_hosts": [],
        "items": [
            {"kind": "verses", "id": "al-fatihah", "title": {"en": "Al-Fatihah"},
             "entries": [{"range": "1:1-7"}]}
        ]
    });
    let mut bytes = serde_json::to_vec_pretty(&skeleton).expect("JSON value");
    bytes.push(b'\n');
    parse_root(&bytes)
        .and_then(|d| Catalog::assemble(d, Vec::new()))
        .map_err(usage)?;
    fs::write(&path, bytes).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    Ok(format!(
        "Wrote {}. Add entries, list media domains in media_hosts, then run saleh catalog check.\n",
        path.display()
    )
    .into_bytes())
}

fn password() -> String {
    std::env::var("SALEH_CATALOG_KEY_PASSWORD").unwrap_or_default()
}

fn keygen(directory: &Path) -> Outcome {
    let public_path = directory.join("catalog.pub");
    let secret_path = directory.join("catalog.key");
    for path in [&public_path, &secret_path] {
        if path.exists() {
            return Err(fail(format!("{} already exists", path.display())));
        }
    }
    fs::create_dir_all(directory).map_err(fail)?;
    let (public, secret) = saleh_catalog::sign::generate_keypair(&password()).map_err(fail)?;
    write_private(&secret_path, secret.as_bytes()).map_err(fail)?;
    fs::write(&public_path, &public).map_err(fail)?;
    let key = PublicKey::decode(&public).map_err(fail)?;
    Ok(format!(
        "Key {}\nPublish {} beside catalog.json.\nKeep {} secret: never commit it.\n",
        key.key_id(),
        public_path.display(),
        secret_path.display()
    )
    .into_bytes())
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

fn sign(path: &Path, secret_key: &Path) -> Outcome {
    let path = if path.is_dir() {
        path.join("catalog.json")
    } else {
        path.to_owned()
    };
    let root = fs::read(&path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    parse_root(&root).map_err(fail)?;
    let secret = fs::read_to_string(secret_key)
        .map_err(|e| fail(format!("{}: {e}", secret_key.display())))?;
    let signature = saleh_catalog::sign::sign_root(&root, &secret, &password()).map_err(fail)?;
    let signature_path = PathBuf::from(format!("{}.minisig", path.display()));
    fs::write(&signature_path, &signature).map_err(fail)?;
    let key_id = signature_key_id(&signature).map_err(fail)?;
    Ok(format!("Signed {} with key {key_id}\n", signature_path.display()).into_bytes())
}

fn install(catalogs: &Catalogs, target: &str, package: Option<&Path>, offline: bool) -> Outcome {
    let (catalog_id, entry_id) = target
        .split_once('/')
        .ok_or_else(|| usage("use CATALOG/ENTRY, for example saleh/quran-id"))?;
    let opened = catalogs
        .open_catalog(catalog_id, false, now())
        .map_err(fail)?;
    warn(&opened);
    let catalog = &opened.loaded.catalog;
    let Some(entry) = catalog.entry(entry_id) else {
        return Err(fail(format!(
            "{catalog_id} has no entry {entry_id}; see saleh catalog show {catalog_id}"
        )));
    };
    let Entry::Edition(edition) = entry else {
        return Err(fail(format!(
            "{entry_id} is a {}, not a text edition; use saleh catalog play",
            entry.kind()
        )));
    };
    if edition.rights.download == Permission::Unknown {
        eprintln!("The publisher's download permission for {entry_id} is not verified.");
    }
    let bytes = match package {
        Some(path) => fs::read(path).map_err(|e| fail(format!("{}: {e}", path.display())))?,
        None if offline => {
            return Err(fail(
                "the edition package downloads from the network; run without --offline or pass --package FILE",
            ));
        }
        None => super::edition::download(catalog, edition).map_err(fail)?,
    };
    let library = Library::for_current_profile().map_err(fail)?;
    let installed = super::edition::install(&library, edition, &bytes)
        .map_err(|e| fail(format!("cannot install {target}: {e}")))?;
    Ok(format!("Available offline\n{installed}\n").into_bytes())
}

fn import_rss(
    catalogs: &Catalogs,
    source: &str,
    id: Option<&str>,
    limit: usize,
    json: bool,
    lang: &str,
) -> Outcome {
    let offline = catalogs.is_offline();
    let xml = super::rss::read_feed(source, offline).map_err(fail)?;
    let feed = super::rss::parse(&xml).map_err(|e| fail(format!("{source}: {e}")))?;
    let id = match id {
        Some(id) => id.to_owned(),
        None => super::rss::slug(&feed.title),
    };
    if id.is_empty() {
        return Err(usage("the feed title gives no catalog ID; pass --id"));
    }
    let path = crate::profile::data_directory()
        .map_err(fail)?
        .join("imported")
        .join(&id)
        .join("catalog.json");
    let path_text = path.to_string_lossy().into_owned();
    if let Some(old) = catalogs.store.get(&id).map_err(fail)? {
        let ours = fs::canonicalize(&path)
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned));
        if old.locations != [path_text.clone()]
            && old.locations != ours.into_iter().collect::<Vec<_>>()
        {
            return Err(fail(format!(
                "catalog {id} is already added from {}; pass --id to choose another ID",
                old.source
            )));
        }
    }
    let sequence = u64::try_from(now()).unwrap_or(1).max(1);
    let imported = super::rss::catalog(&feed, &id, source, limit, sequence, |url| {
        if offline {
            Err(
                "the feed gives no digest for its audio, and computing it needs a connection"
                    .into(),
            )
        } else {
            eprintln!("Reading {url} to compute its digest");
            super::rss::download_digest(url)
        }
    });
    let count = imported.catalog["items"].as_array().map_or(0, Vec::len);
    for reason in &imported.skipped {
        eprintln!("Skipped {reason}");
    }
    if count == 0 {
        return Err(fail(format!(
            "{source} has no item Saleh can play; nothing was imported"
        )));
    }
    let parent = path.parent().expect("catalog path has a folder");
    fs::create_dir_all(parent).map_err(|e| fail(format!("{}: {e}", parent.display())))?;
    let mut text = serde_json::to_vec_pretty(&imported.catalog).expect("JSON value");
    text.push(b'\n');
    fs::write(&path, text).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    let added = add(catalogs, &path_text, None, true, true, json, lang)?;
    if json {
        let mut value: Value = serde_json::from_slice(&added).map_err(fail)?;
        value["skipped"] = imported.skipped.clone().into();
        return Ok(json_doc(value));
    }
    Ok(added)
}

fn play(
    catalogs: &Catalogs,
    target: &str,
    surah: Option<u16>,
    output: Option<&str>,
    from_start: bool,
    offline: bool,
    language: Language,
) -> Outcome {
    if offline {
        return Err(fail(
            "catalog entries stream from the network; run without --offline",
        ));
    }
    let (catalog_id, entry) = target
        .split_once('/')
        .ok_or_else(|| usage("use CATALOG/ENTRY, for example saleh/mahmoud-husary-r1"))?;
    let surah = surah
        .map(SurahId::try_from)
        .transpose()
        .map_err(|e| usage(e.to_string()))?;
    let opened = catalogs
        .open_catalog(catalog_id, false, now())
        .map_err(fail)?;
    warn(&opened);
    let Some(steps) = playlist(&opened.loaded.catalog, entry) else {
        let play = resolve(&opened.loaded.catalog, entry, surah).map_err(fail)?;
        play_one(&opened, entry, play, output, from_start, language)?;
        return Ok(Vec::new());
    };
    for step in steps {
        let other;
        let source = match &step.catalog {
            Some(id) if id != catalog_id => match catalogs.open_catalog(id, false, now()) {
                Ok(o) => {
                    other = o;
                    &other
                }
                Err(_) => {
                    eprintln!("Skipping {id}/{}: catalog {id} is not added.", step.entry);
                    continue;
                }
            },
            _ => &opened,
        };
        let surahs: Vec<Option<SurahId>> = if step.surahs.is_empty() {
            vec![None]
        } else {
            step.surahs.iter().copied().map(Some).collect()
        };
        for surah in surahs {
            match resolve(&source.loaded.catalog, &step.entry, surah) {
                Ok(play) => play_one(source, &step.entry, play, output, from_start, language)?,
                Err(error @ (SourceError::NoSuchEntry { .. } | SourceError::NeedsSurah { .. })) => {
                    eprintln!("Skipping {}: {error}", step.entry);
                }
                Err(error) => return Err(fail(error)),
            }
        }
    }
    Ok(Vec::new())
}

fn play_one(
    opened: &Opened,
    entry_id: &str,
    play: Play,
    output: Option<&str>,
    from_start: bool,
    language: Language,
) -> Result<(), (u8, String)> {
    let catalog = &opened.loaded.catalog;
    let entry = catalog.entry(entry_id).expect("resolved entry");
    let lang = language.code();
    if let Some(Permission::Unknown) = stream_permission(entry) {
        eprintln!("The publisher's streaming permission for {entry_id} is not verified.");
    }
    match play {
        Play::Provider {
            provider,
            code,
            surah,
        } => {
            if provider != "mp3quran" {
                return Err(fail(format!(
                    "{entry_id} uses provider {provider}, which this version of Saleh does not support"
                )));
            }
            let api = crate::catalog::online(false, language).map_err(fail)?;
            let recording = api.resolve(&code, surah).map_err(fail)?;
            playback::stream(recording, output, from_start).map_err(fail)
        }
        Play::Media(file) => {
            let track = super::play::media_track(catalog, entry, file, lang).map_err(fail)?;
            let track =
                super::play::follow_redirects(track, &catalog.root.media_hosts).map_err(fail)?;
            playback::stream_track(track, output, from_start).map_err(fail)
        }
    }
}

fn default_title(kind: &str, lang: &str) -> &'static str {
    match (kind, lang) {
        ("playlist", "id") => "Daftar putar saya",
        ("playlist", _) => "My playlist",
        (_, "id") => "Daftar bacaan saya",
        _ => "My reading list",
    }
}

/// `CATALOG/ENTRY` and the entry it names.
fn find_entry(catalogs: &Catalogs, target: &str) -> Result<(String, Entry), (u8, String)> {
    let (catalog_id, entry_id) = target
        .split_once('/')
        .ok_or_else(|| usage("use CATALOG/ENTRY, for example saleh/husary-murattal"))?;
    let opened = catalogs
        .open_catalog(catalog_id, false, now())
        .map_err(fail)?;
    warn(&opened);
    let entry = opened
        .loaded
        .catalog
        .entry(entry_id)
        .cloned()
        .ok_or_else(|| fail(format!("{catalog_id} has no entry {entry_id}")))?;
    Ok((catalog_id.to_owned(), entry))
}

fn mine_command(catalogs: &mut Catalogs, command: MineCommand, lang: &str) -> Outcome {
    use super::mine;
    let time = now();
    match command {
        MineCommand::List { json } => mine_list(catalogs, json, lang),
        MineCommand::Save { target } => {
            let (catalog, entry) = find_entry(catalogs, &target)?;
            match mine::copy(&mut catalogs.store, &catalog, &entry, time).map_err(fail)? {
                mine::Saved::Added(id) => {
                    Ok(format!("Saved {target} to My catalog as {id}\n").into_bytes())
                }
                mine::Saved::Already(id) => {
                    Ok(format!("{target} is already in My catalog as {id}\n").into_bytes())
                }
            }
        }
        MineCommand::Add {
            target,
            surahs,
            to,
            title,
        } => {
            let (catalog, entry) = find_entry(catalogs, &target)?;
            let surahs = surahs
                .map(|s| s.parse::<saleh_catalog::SurahSet>())
                .transpose()
                .map_err(usage)?;
            match (&entry, &surahs) {
                (Entry::Recitation(r), Some(s)) if !s.is_subset(&r.surahs) => {
                    return Err(fail(format!(
                        "{target} has surahs {}, not all of {s}",
                        r.surahs
                    )));
                }
                (Entry::Recitation(_), _) | (Entry::Recording(_), None) => {}
                (Entry::Recording(_), Some(_)) => {
                    return Err(usage("--surahs applies only to reciters"));
                }
                _ => {
                    return Err(fail(format!(
                        "{target} is a {}; a playlist plays reciters and recordings",
                        entry.kind()
                    )));
                }
            }
            let item = saleh_catalog::CollectionEntry {
                catalog: Some(catalog),
                reference: entry.id().to_owned(),
                surahs,
            };
            let title = title.unwrap_or_else(|| default_title("playlist", lang).to_owned());
            let added =
                mine::add_to_playlist(&mut catalogs.store, to.as_deref(), &title, item, time)
                    .map_err(fail)?;
            Ok(added_text(&target, &added).into_bytes())
        }
        MineCommand::Read {
            range,
            to,
            title,
            note,
        } => {
            let span = saleh_catalog::VerseSpan::try_from(range.clone()).map_err(usage)?;
            let title = title.unwrap_or_else(|| default_title("reading", lang).to_owned());
            let added = mine::add_to_reading_list(
                &mut catalogs.store,
                to.as_deref(),
                &title,
                span,
                note.as_deref(),
                time,
            )
            .map_err(fail)?;
            Ok(added_text(&range, &added).into_bytes())
        }
        MineCommand::Remove { id, item: Some(n) } => {
            let index = n
                .checked_sub(1)
                .ok_or_else(|| usage("items are numbered from 1"))?;
            let gone = mine::remove_item(&mut catalogs.store, &id, index, time).map_err(fail)?;
            Ok(if gone {
                format!("Removed item {n}; {id} was empty and is removed too\n")
            } else {
                format!("Removed item {n} of {id}\n")
            }
            .into_bytes())
        }
        MineCommand::Remove { id, item: None } => {
            let removed = mine::remove(&mut catalogs.store, &id, time)
                .map_err(fail)?
                .ok_or_else(|| fail(format!("My catalog has no {id}")))?;
            let mut text = format!("Removed {id}\n");
            if removed.items > 0 {
                let _ = writeln!(
                    text,
                    "Also removed {} playlist item(s) that played it",
                    removed.items
                );
            }
            for list in &removed.lists {
                let _ = writeln!(text, "Removed {list}, which had no items left");
            }
            Ok(text.into_bytes())
        }
        MineCommand::Rename { id, title } => {
            mine::rename(&mut catalogs.store, &id, &title, time).map_err(fail)?;
            Ok(format!("Renamed {id} to {}\n", title.trim()).into_bytes())
        }
        MineCommand::Import { path, key } => {
            let key = key
                .as_deref()
                .map(PublicKey::decode)
                .transpose()
                .map_err(usage)?;
            let imported =
                mine::import(&mut catalogs.store, &path, key.as_ref(), time).map_err(fail)?;
            let mut text = format!(
                "Imported {} entr{} into My catalog",
                imported.added.len(),
                if imported.added.len() == 1 {
                    "y"
                } else {
                    "ies"
                }
            );
            if !imported.added.is_empty() {
                let _ = write!(text, ": {}", imported.added.join(", "));
            }
            text.push('\n');
            if !imported.skipped.is_empty() {
                let _ = writeln!(
                    text,
                    "Skipped, already saved: {}",
                    imported.skipped.join(", ")
                );
            }
            Ok(text.into_bytes())
        }
    }
}

fn added_text(what: &str, added: &super::mine::Added) -> String {
    if added.already {
        format!("{what} is already in {} ({})\n", added.title, added.list)
    } else if added.created {
        format!("Made {} ({}) and added {what}\n", added.title, added.list)
    } else {
        format!("Added {what} to {} ({})\n", added.title, added.list)
    }
}

fn mine_list(catalogs: &Catalogs, json: bool, lang: &str) -> Outcome {
    let entries = catalogs.store.mine().map_err(fail)?;
    let items = |entry: &Entry| -> Vec<String> {
        match entry {
            Entry::Collection(c) => c
                .entries
                .iter()
                .map(|i| {
                    let target = match &i.catalog {
                        Some(catalog) => format!("{catalog}/{}", i.reference),
                        None => format!("{}/{}", super::mine::ID, i.reference),
                    };
                    match &i.surahs {
                        Some(s) => format!("{target} surah {s}"),
                        None => target,
                    }
                })
                .collect(),
            Entry::Verses(v) => v
                .entries
                .iter()
                .map(|n| match &n.note {
                    Some(note) => format!("{} ({})", n.range, note.get(lang)),
                    None => n.range.to_string(),
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    if json {
        let rows: Vec<Value> = entries
            .iter()
            .map(|e| {
                json!({"id": e.id(), "kind": e.kind(), "title": e.title(lang),
                       "detail": detail(e, lang), "items": items(e)})
            })
            .collect();
        return Ok(json_doc(json!({"schema_version": 1, "entries": rows})));
    }
    if entries.is_empty() {
        return Ok(
            b"My catalog is empty. Save a reciter with saleh catalog mine save CATALOG/ENTRY, \
or start a playlist with saleh catalog mine add CATALOG/ENTRY.\n"
                .to_vec(),
        );
    }
    let mut out = String::new();
    for entry in &entries {
        let _ = writeln!(
            out,
            "{}  {}  {}  {}",
            entry.id(),
            entry.kind(),
            entry.title(lang),
            detail(entry, lang)
        );
        for (n, item) in items(entry).iter().enumerate() {
            let _ = writeln!(out, "    {}. {item}", n + 1);
        }
    }
    Ok(out.into_bytes())
}

fn export(
    catalogs: &Catalogs,
    entries: &[String],
    output: &Path,
    id: &str,
    title: &str,
    publisher: &str,
    secret_key: Option<&Path>,
) -> Outcome {
    use super::mine;
    let secret = secret_key
        .map(|path| fs::read_to_string(path).map_err(|e| fail(format!("{}: {e}", path.display()))))
        .transpose()?;
    let password = password();
    let path = if output.is_dir() {
        output.join("catalog.json")
    } else {
        output.to_owned()
    };
    let exported = mine::export(
        &catalogs.store,
        entries,
        &path,
        &mine::Export {
            id,
            title,
            publisher,
            secret_key: secret.as_deref().map(|key| (key, password.as_str())),
        },
        now(),
    )
    .map_err(fail)?;
    let mut text = format!(
        "Wrote {} with {} entr{}",
        path.display(),
        exported.entries,
        if exported.entries == 1 { "y" } else { "ies" }
    );
    if !exported.included.is_empty() {
        let _ = write!(
            text,
            " (with {}, which its playlists play)",
            exported.included.join(", ")
        );
    }
    text.push('\n');
    match exported.signed {
        Some(key) => {
            let _ = writeln!(text, "Signed {}.minisig with key {key}", path.display());
        }
        None => text.push_str("Not signed: others will see it as unverified.\n"),
    }
    Ok(text.into_bytes())
}
