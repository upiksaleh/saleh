//! Parse catalog files and validate them before anything is rendered or played.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::error::{Error, Problem, Result};
use crate::model::{Entry, KINDS, Root, SCHEMA, Section};
use crate::text::{self, MAX_DESCRIPTION_CHARS, MAX_TITLE_CHARS};
use crate::url::{HttpsUrl, host_allowed, relative_path, valid_host};

/// Largest root or shard file accepted.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Most shards a root may list.
pub const MAX_SECTIONS: usize = 64;
/// Most entries in one root or shard file.
pub const MAX_ITEMS: usize = 50_000;
const MAX_STRING_CHARS: usize = 8192;

/// A parsed root file: metadata plus any entries listed inline.
#[derive(Clone, Debug)]
pub struct Document {
    pub root: Root,
    pub items: Vec<Entry>,
    /// Entries with an unknown `kind` that were skipped.
    pub skipped: usize,
}

/// Entries read from one shard.
#[derive(Clone, Debug)]
pub struct Shard {
    pub section: String,
    pub items: Vec<Entry>,
    pub skipped: usize,
}

/// A validated catalog: root metadata and the entries of all its files.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub root: Root,
    pub entries: Vec<Entry>,
    /// The section each entry came from, or `None` for inline entries.
    pub entry_sections: Vec<Option<String>>,
    pub skipped: usize,
}

impl Catalog {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id() == id)
    }

    /// Validate a root and its shards together, e.g. that entry IDs are unique
    /// and that collections refer to playable entries.
    pub fn assemble(document: Document, shards: Vec<Shard>) -> Result<Self> {
        let mut problems = Vec::new();
        let mut entries = Vec::new();
        let mut entry_sections = Vec::new();
        let mut skipped = document.skipped;
        for entry in document.items {
            entries.push(entry);
            entry_sections.push(None);
        }
        let listed: HashSet<&str> = document
            .root
            .sections
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        for shard in shards {
            if !listed.contains(shard.section.as_str()) {
                problems.push(problem("root", format!("no section {}", shard.section)));
            }
            skipped += shard.skipped;
            for entry in shard.items {
                entries.push(entry);
                entry_sections.push(Some(shard.section.clone()));
            }
        }
        let mut ids = HashSet::new();
        for entry in &entries {
            if !ids.insert(entry.id()) {
                problems.push(problem(&location(entry), "entry ID is used twice".into()));
            }
        }
        let by_id: HashMap<&str, &Entry> = entries.iter().map(|e| (e.id(), e)).collect();
        for entry in &entries {
            if let Entry::Collection(collection) = entry {
                for (i, item) in collection.entries.iter().enumerate() {
                    if item
                        .catalog
                        .as_deref()
                        .is_some_and(|c| c != document.root.id)
                    {
                        continue;
                    }
                    let at = format!("{} item {}", location(entry), i + 1);
                    match by_id.get(item.reference.as_str()) {
                        None => problems.push(problem(
                            &at,
                            format!("refers to missing entry {}", item.reference),
                        )),
                        Some(Entry::Recitation(target)) => {
                            if let Some(surahs) = &item.surahs {
                                if !surahs.is_subset(&target.surahs) {
                                    problems.push(problem(
                                        &at,
                                        format!("surahs {surahs} are outside {}", target.id),
                                    ));
                                }
                            }
                        }
                        Some(Entry::Recording(_)) if item.surahs.is_none() => {}
                        Some(Entry::Recording(_)) => {
                            problems.push(problem(&at, "surahs apply only to recitations".into()));
                        }
                        Some(other) => problems.push(problem(
                            &at,
                            format!(
                                "{} is a {}, not something to play",
                                other.id(),
                                other.kind()
                            ),
                        )),
                    }
                }
            }
        }
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        Ok(Self {
            root: document.root,
            entries,
            entry_sections,
            skipped,
        })
    }
}

fn problem(location: &str, message: String) -> Problem {
    Problem {
        location: location.to_owned(),
        message,
    }
}

fn location(entry: &Entry) -> String {
    format!("entry {}", entry.id())
}

fn read_json(bytes: &[u8], what: &str) -> Result<serde_json::Map<String, Value>> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::TooLarge {
            what: what.to_owned(),
            limit: MAX_FILE_BYTES,
        });
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|source| Error::Json {
        what: what.to_owned(),
        source,
    })?;
    let Value::Object(object) = value else {
        return Err(Error::Invalid(vec![problem(
            what,
            "must be a JSON object".into(),
        )]));
    };
    match object.get("schema").and_then(Value::as_str) {
        Some(SCHEMA) => {}
        Some(found) if found.starts_with("saleh.catalog/") => {
            return Err(Error::NewerSchema {
                what: what.to_owned(),
                found: found.to_owned(),
            });
        }
        _ => {
            return Err(Error::Invalid(vec![problem(
                what,
                format!("schema must be {SCHEMA}"),
            )]));
        }
    }
    Ok(object)
}

/// Clean every string so no terminal escapes or bidi overrides reach the screen.
fn clean_strings(value: &mut Value, at: &str, problems: &mut Vec<Problem>) {
    match value {
        Value::String(s) => {
            if s.chars().count() > MAX_STRING_CHARS {
                problems.push(problem(
                    at,
                    format!("a text value is longer than {MAX_STRING_CHARS} characters"),
                ));
            } else if text::has_unsafe_chars(s) {
                *s = text::clean(s);
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|v| clean_strings(v, at, problems)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|v| clean_strings(v, at, problems)),
        _ => {}
    }
}

fn read_items(
    value: Option<Value>,
    what: &str,
    root: &Root,
    problems: &mut Vec<Problem>,
) -> (Vec<Entry>, usize) {
    let mut entries = Vec::new();
    let mut skipped = 0;
    let items = match value {
        None => return (entries, 0),
        Some(Value::Array(items)) => items,
        Some(_) => {
            problems.push(problem(what, "items must be a list".into()));
            return (entries, 0);
        }
    };
    if items.len() > MAX_ITEMS {
        problems.push(problem(what, format!("more than {MAX_ITEMS} entries")));
        return (entries, 0);
    }
    for (index, mut item) in items.into_iter().enumerate() {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let at = if id.is_empty() {
            format!("{what} item {}", index + 1)
        } else {
            format!("entry {id}")
        };
        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
            problems.push(problem(&at, "missing kind".into()));
            continue;
        };
        if !KINDS.contains(&kind) {
            skipped += 1;
            continue;
        }
        clean_strings(&mut item, &at, problems);
        match serde_json::from_value::<Entry>(item) {
            Ok(mut entry) => {
                check_entry(&mut entry, root, problems);
                entries.push(entry);
            }
            Err(error) => problems.push(problem(&at, error.to_string())),
        }
    }
    (entries, skipped)
}

/// Parse and validate a root file.
pub fn parse_root(bytes: &[u8]) -> Result<Document> {
    let mut object = read_json(bytes, "catalog root")?;
    let items = object.remove("items");
    let mut problems = Vec::new();
    let mut meta = Value::Object(object);
    clean_strings(&mut meta, "root", &mut problems);
    let mut root: Root = serde_json::from_value(meta)
        .map_err(|error| Error::Invalid(vec![problem("root", error.to_string())]))?;
    check_root(&mut root, &mut problems);
    let (items, skipped) = read_items(items, "root", &root, &mut problems);
    if root.sections.is_empty() && items.is_empty() && skipped == 0 {
        problems.push(problem(
            "root",
            "catalog has no sections and no items".into(),
        ));
    }
    if !problems.is_empty() {
        return Err(Error::Invalid(problems));
    }
    Ok(Document {
        root,
        items,
        skipped,
    })
}

/// Parse and validate one shard listed by `root`. Digest checks are done by
/// [`crate::verify`].
pub fn parse_shard(bytes: &[u8], root: &Root, section: &Section) -> Result<Shard> {
    let what = format!("section {}", section.id);
    let mut object = read_json(bytes, &what)?;
    let mut problems = Vec::new();
    let (items, skipped) = read_items(object.remove("items"), &what, root, &mut problems);
    if !problems.is_empty() {
        return Err(Error::Invalid(problems));
    }
    Ok(Shard {
        section: section.id.clone(),
        items,
        skipped,
    })
}

pub(crate) fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

pub(crate) fn valid_sha256(value: &mut str) -> bool {
    if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        value.make_ascii_lowercase();
        true
    } else {
        false
    }
}

fn check_https(
    value: &str,
    at: &str,
    field: &str,
    problems: &mut Vec<Problem>,
) -> Option<HttpsUrl> {
    match HttpsUrl::parse(value) {
        Ok(url) => Some(url),
        Err(message) => {
            problems.push(problem(at, format!("{field}: {message}")));
            None
        }
    }
}

fn check_media(value: &str, root: &Root, at: &str, field: &str, problems: &mut Vec<Problem>) {
    if let Some(url) = check_https(value, at, field, problems) {
        if !host_allowed(url.host(), &root.media_hosts) {
            problems.push(problem(
                at,
                format!("{field}: host {} is not in media_hosts", url.host()),
            ));
        }
    }
}

fn check_root(root: &mut Root, problems: &mut Vec<Problem>) {
    let at = "root";
    if !valid_id(&root.id) {
        problems.push(problem(
            at,
            "id must be 1-64 lowercase letters, digits or hyphens".into(),
        ));
    }
    if root.title.is_empty() {
        problems.push(problem(at, "title is empty".into()));
    }
    if root
        .title
        .languages()
        .chain(root.description.iter().flat_map(|d| d.languages()))
        .any(|l| !text::language_tag(l))
    {
        problems.push(problem(
            at,
            "text keys must be language tags such as id or en".into(),
        ));
    }
    root.title.limit(MAX_TITLE_CHARS);
    if let Some(d) = root.description.as_mut() {
        d.limit(MAX_DESCRIPTION_CHARS);
    }
    root.publisher.name = text::truncate(root.publisher.name.trim(), MAX_TITLE_CHARS);
    if root.publisher.name.is_empty() {
        problems.push(problem(at, "publisher.name is empty".into()));
    }
    for (field, value) in [
        ("publisher.url", &root.publisher.url),
        ("publisher.contact", &root.publisher.contact),
    ] {
        if let Some(value) = value {
            check_https(value, at, field, problems);
        }
    }
    if root.languages.iter().any(|l| !text::language_tag(l)) {
        problems.push(problem(at, "languages must be language tags".into()));
    }
    for host in &mut root.media_hosts {
        host.make_ascii_lowercase();
        if !valid_host(host) {
            problems.push(problem(
                at,
                format!("media_hosts: {host:?} is not a domain name"),
            ));
        }
    }
    for mirror in &root.mirrors {
        check_https(mirror, at, "mirrors", problems);
    }
    if root.sections.len() > MAX_SECTIONS {
        problems.push(problem(at, format!("more than {MAX_SECTIONS} sections")));
    }
    let mut ids = HashSet::new();
    for section in &mut root.sections {
        let at = format!("section {}", section.id);
        if !valid_id(&section.id) || !ids.insert(section.id.clone()) {
            problems.push(problem(
                &at,
                "section id must be unique lowercase letters, digits or hyphens".into(),
            ));
        }
        section.title.limit(MAX_TITLE_CHARS);
        if !relative_path(&section.href) {
            problems.push(problem(
                &at,
                "href must be a relative path without ..".into(),
            ));
        }
        if !valid_sha256(&mut section.sha256) {
            problems.push(problem(&at, "sha256 must be 64 hexadecimal digits".into()));
        }
        if section.bytes == 0 || section.bytes > MAX_FILE_BYTES {
            problems.push(problem(
                &at,
                format!("bytes must be between 1 and {MAX_FILE_BYTES}"),
            ));
        }
    }
}

fn check_entry(entry: &mut Entry, root: &Root, problems: &mut Vec<Problem>) {
    let at = location(entry);
    if !valid_id(entry.id()) {
        problems.push(problem(
            &at,
            "id must be 1-64 lowercase letters, digits or hyphens".into(),
        ));
    }
    for text in entry.texts_mut() {
        if text.languages().any(|l| !text::language_tag(l)) {
            problems.push(problem(
                &at,
                "text keys must be language tags such as id or en".into(),
            ));
        }
        text.limit(MAX_TITLE_CHARS);
    }
    match entry {
        Entry::Recitation(r) => {
            if r.reciter.name.is_empty() {
                problems.push(problem(&at, "reciter.name is empty".into()));
            }
            match (&r.source, &mut r.files) {
                (Some(_), Some(_)) | (None, None) => {
                    problems.push(problem(
                        &at,
                        "a recitation needs exactly one of source or files".into(),
                    ));
                }
                (Some(source), None) => {
                    if !valid_token(&source.provider) {
                        problems.push(problem(
                            &at,
                            "source.provider must be a lowercase name".into(),
                        ));
                    }
                    if source.code.is_empty()
                        || source.code.len() > 200
                        || source.code.contains(char::is_whitespace)
                    {
                        problems.push(problem(&at, "source.code is empty or has spaces".into()));
                    } else if source.provider == "mp3quran" && !mp3quran_code(&source.code) {
                        problems.push(problem(
                            &at,
                            "source.code must look like RECITER/rNUMBER for mp3quran".into(),
                        ));
                    }
                }
                (None, Some(files)) => {
                    if !files.base.ends_with('/') {
                        problems.push(problem(&at, "files.base must end with /".into()));
                    }
                    check_media(&files.base, root, &at, "files.base", problems);
                    match &files.pattern {
                        Some(p) if !pattern_ok(p) => problems.push(problem(
                            &at,
                            "files.pattern must contain {surah} or {surah:0N} and stay below files.base".into(),
                        )),
                        _ => {}
                    }
                    for (key, file) in &files.by_surah {
                        match key
                            .parse::<u16>()
                            .ok()
                            .and_then(|n| saleh_quran::SurahId::try_from(n).ok())
                        {
                            Some(s) if r.surahs.contains(s) => {}
                            _ => problems.push(problem(
                                &at,
                                format!("files.by_surah: surah {key} is outside {}", r.surahs),
                            )),
                        }
                        if !relative_path(file) {
                            problems.push(problem(
                                &at,
                                format!("files.by_surah: {file:?} must be a relative path"),
                            ));
                        }
                    }
                    if files.pattern.is_none() {
                        let missing = r
                            .surahs
                            .surahs()
                            .iter()
                            .find(|s| !files.by_surah.contains_key(&s.to_string()));
                        if let Some(s) = missing {
                            problems.push(problem(
                                &at,
                                format!("files has no pattern and no file for surah {s}"),
                            ));
                        }
                    }
                    for (key, asset) in &mut files.assets {
                        match key
                            .parse::<u16>()
                            .ok()
                            .and_then(|n| saleh_quran::SurahId::try_from(n).ok())
                        {
                            Some(s) if r.surahs.contains(s) => {}
                            _ => problems.push(problem(
                                &at,
                                format!("files.assets: surah {key} is outside {}", r.surahs),
                            )),
                        }
                        if asset.sha256.as_mut().is_some_and(|d| !valid_sha256(d)) {
                            problems.push(problem(
                                &at,
                                format!("files.assets.{key}.sha256 must be 64 hexadecimal digits"),
                            ));
                        }
                        if asset.bytes == Some(0) {
                            problems.push(problem(
                                &at,
                                format!("files.assets.{key}.bytes must be positive"),
                            ));
                        }
                    }
                }
            }
        }
        Entry::Recording(r) => {
            if r.title.is_empty() {
                problems.push(problem(&at, "title is empty".into()));
            }
            check_media(&r.media.url, root, &at, "media.url", problems);
            if !valid_sha256(&mut r.media.sha256) {
                problems.push(problem(
                    &at,
                    "media.sha256 must be 64 hexadecimal digits".into(),
                ));
            }
            if r.media.bytes == Some(0) {
                problems.push(problem(&at, "media.bytes must be positive".into()));
            }
            if let Some(surah) = r.surah {
                match saleh_quran::SurahId::try_from(surah) {
                    Err(e) => problems.push(problem(&at, e.to_string())),
                    Ok(s) if r.verses.is_some_and(|v| v.surah() != s) => {
                        problems.push(problem(&at, "surah and verses disagree".into()));
                    }
                    Ok(_) => {}
                }
            }
            if let Some(timings) = &mut r.timings {
                if !relative_path(&timings.href) {
                    problems.push(problem(&at, "timings.href must be a relative path".into()));
                }
                if !valid_sha256(&mut timings.sha256) {
                    problems.push(problem(
                        &at,
                        "timings.sha256 must be 64 hexadecimal digits".into(),
                    ));
                }
            }
        }
        Entry::Collection(c) => {
            if c.title.is_empty() || c.entries.is_empty() {
                problems.push(problem(
                    &at,
                    "a collection needs a title and at least one entry".into(),
                ));
            }
            if let Some(d) = c.description.as_mut() {
                d.limit(MAX_DESCRIPTION_CHARS);
            }
            for item in &c.entries {
                if item.catalog.as_deref().is_some_and(|id| !valid_id(id))
                    || !valid_id(&item.reference)
                {
                    problems.push(problem(
                        &at,
                        format!("invalid reference {:?}", item.reference),
                    ));
                }
            }
        }
        Entry::Verses(v) => {
            if v.title.is_empty() || v.entries.is_empty() {
                problems.push(problem(
                    &at,
                    "a verse list needs a title and at least one range".into(),
                ));
            }
            for note in &mut v.entries {
                if let Some(text) = note.note.as_mut() {
                    text.limit(MAX_DESCRIPTION_CHARS);
                }
            }
        }
        Entry::Edition(e) => {
            if !matches!(e.edition_type.as_str(), "arabic_text" | "translation") {
                problems.push(problem(
                    &at,
                    "type must be arabic_text or translation".into(),
                ));
            }
            if !text::language_tag(&e.language) {
                problems.push(problem(&at, "language must be a language tag".into()));
            }
            check_media(&e.package.url, root, &at, "package.url", problems);
            if !valid_sha256(&mut e.package.sha256)
                || e.package
                    .manifest_sha256
                    .as_mut()
                    .is_some_and(|d| !valid_sha256(d))
            {
                problems.push(problem(
                    &at,
                    "package digests must be 64 hexadecimal digits".into(),
                ));
            }
        }
        Entry::Link(l) => {
            check_https(&l.url, &at, "url", problems);
            if let Some(key) = &l.public_key {
                if minisign_verify::PublicKey::from_base64(key).is_err() {
                    problems.push(problem(
                        &at,
                        "public_key is not a minisign public key".into(),
                    ));
                }
            }
        }
    }
    let attribution = match entry {
        Entry::Recitation(r) => r.attribution.as_ref(),
        Entry::Recording(r) => r.attribution.as_ref(),
        Entry::Edition(e) => e.attribution.as_ref(),
        _ => None,
    };
    if let Some(a) = attribution {
        for url in [&a.license_url, &a.terms_url].into_iter().flatten() {
            check_https(url, &at, "attribution", problems);
        }
    }
}

fn valid_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 40
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn mp3quran_code(code: &str) -> bool {
    code.split_once("/r").is_some_and(|(reciter, n)| {
        !reciter.is_empty()
            && reciter
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
    })
}

fn pattern_ok(pattern: &str) -> bool {
    let sample = crate::source::fill_pattern(pattern, 1);
    sample.is_some_and(|s| s != pattern && relative_path(&s))
}
