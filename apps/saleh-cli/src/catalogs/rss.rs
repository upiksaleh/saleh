//! `saleh catalog import-rss`: a local catalog of recordings from a feed.
//!
//! Each item with an HTTPS enclosure becomes a `recording`. A recording needs
//! the SHA-256 of its audio: it comes from the item's Podcasting 2.0
//! `podcast:integrity` tag when present, otherwise Saleh downloads the
//! enclosure once to compute it. Enclosures that are not HTTPS are refused.
//! The catalog lists the enclosure hosts, and the hosts they redirect to, in
//! `media_hosts`. It is not signed, so it is added as unverified.

use std::io::Read;
use std::time::Duration;

use base64::Engine as _;
use quick_xml::events::{BytesStart, Event};
use saleh_catalog::url::HttpsUrl;
use saleh_catalog::verify::sha256_hex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::profile::StoreResult;

/// The largest enclosure Saleh downloads to compute its digest.
const MAX_ENCLOSURE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Feed {
    pub(crate) title: String,
    pub(crate) author: String,
    pub(crate) language: String,
    pub(crate) link: String,
    pub(crate) items: Vec<Item>,
}

#[derive(Debug, Default)]
pub(crate) struct Item {
    pub(crate) title: String,
    pub(crate) guid: String,
    pub(crate) url: String,
    pub(crate) bytes: Option<u64>,
    pub(crate) format: Option<String>,
    pub(crate) duration_ms: Option<u64>,
    /// From `podcast:integrity type="sri"`, as lowercase hex.
    pub(crate) sha256: Option<String>,
}

/// Read the channel and its items from RSS 2.0 XML.
pub(crate) fn parse(xml: &[u8]) -> StoreResult<Feed> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut feed = Feed::default();
    let mut item: Option<Item> = None;
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) => {
                let name = name(&e);
                if name == "item" {
                    item = Some(Item::default());
                }
                if let Some(item) = item.as_mut() {
                    attributes(&e, &name, item);
                }
                path.push(name);
                text.clear();
            }
            Event::Empty(e) => {
                if let Some(item) = item.as_mut() {
                    attributes(&e, &name(&e), item);
                }
            }
            Event::Text(e) => text.push_str(&e.decode()?),
            Event::CData(e) => text.push_str(&e.decode()?),
            Event::GeneralRef(e) => {
                let entity = e.decode()?;
                let resolved = match entity.as_ref() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => e.resolve_char_ref()?,
                };
                if let Some(c) = resolved {
                    text.push(c);
                }
            }
            Event::End(_) => {
                let Some(name) = path.pop() else { continue };
                let value = text.trim().to_owned();
                text.clear();
                match (item.as_mut(), name.as_str()) {
                    (Some(_), "item") => feed.items.extend(item.take()),
                    (Some(item), "title") => item.title = value,
                    (Some(item), "guid") => item.guid = value,
                    (Some(item), "itunes:duration") => item.duration_ms = duration(&value),
                    (None, "title") if path.last().is_some_and(|p| p == "channel") => {
                        feed.title = value;
                    }
                    (None, "language") => feed.language = value,
                    (None, "link") if path.last().is_some_and(|p| p == "channel") => {
                        feed.link = value;
                    }
                    (None, "itunes:author") => feed.author = value,
                    _ => (),
                }
            }
            Event::Eof => break,
            _ => (),
        }
        buf.clear();
    }
    if feed.title.is_empty() {
        return Err("this is not an RSS feed: it has no channel title".into());
    }
    Ok(feed)
}

fn name(e: &BytesStart) -> String {
    String::from_utf8_lossy(e.name().as_ref()).into_owned()
}

fn attribute(e: &BytesStart, key: &str) -> Option<String> {
    e.try_get_attribute(key)
        .ok()
        .flatten()
        .and_then(|a| a.unescape_value().ok().map(|v| v.trim().to_owned()))
}

fn attributes(e: &BytesStart, name: &str, item: &mut Item) {
    match name {
        "enclosure" => {
            item.url = attribute(e, "url").unwrap_or_default();
            item.bytes = attribute(e, "length")
                .and_then(|v| v.parse().ok())
                .filter(|&n| n > 0);
            item.format = attribute(e, "type").and_then(|t| match t.as_str() {
                "audio/mpeg" | "audio/mp3" => Some("mp3".into()),
                "audio/mp4" | "audio/x-m4a" | "audio/aac" => Some("m4a".into()),
                "audio/ogg" | "audio/opus" => Some("ogg".into()),
                _ => None,
            });
        }
        "podcast:integrity" if attribute(e, "type").as_deref() == Some("sri") => {
            item.sha256 = attribute(e, "value").and_then(|v| sri_sha256(&v));
        }
        _ => (),
    }
}

/// The hex digest from an SRI value such as `sha256-BASE64`.
fn sri_sha256(value: &str) -> Option<String> {
    value.split_whitespace().find_map(|part| {
        let encoded = part.strip_prefix("sha256-")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        (bytes.len() == 32).then(|| hex(&bytes))
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// `HH:MM:SS`, `MM:SS` or seconds.
fn duration(value: &str) -> Option<u64> {
    let mut seconds = 0u64;
    for part in value.split(':') {
        seconds = seconds
            .checked_mul(60)?
            .checked_add(part.trim().parse().ok()?)?;
    }
    seconds.checked_mul(1000).filter(|&ms| ms > 0)
}

/// A surah number named in an episode title: `Surah 18`, `Surat 18`,
/// `QS 18`, or a leading `018`.
pub(crate) fn surah_in_title(title: &str) -> Option<u16> {
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let number = |w: &str| w.parse::<u16>().ok().filter(|n| (1..=114).contains(n));
    let named = words.windows(2).find_map(|pair| {
        matches!(pair[0], "surah" | "surat" | "sura" | "qs")
            .then(|| number(pair[1]))
            .flatten()
    });
    named.or_else(|| {
        let first = title
            .trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()?;
        (first.len() == 3).then(|| number(first)).flatten()
    })
}

/// Lowercase letters, digits and hyphens, at most 64.
pub(crate) fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let mut out = out.trim_end_matches('-').to_owned();
    out.truncate(64);
    out.trim_end_matches('-').to_owned()
}

/// What happened to each feed item.
pub(crate) struct Imported {
    pub(crate) catalog: Value,
    pub(crate) skipped: Vec<String>,
}

/// Build a catalog from `feed`. `digest` downloads an enclosure and returns its
/// SHA-256, its size, and the hosts it passed through; it is not called for
/// items that carry their digest, and it returns an error offline.
pub(crate) fn catalog(
    feed: &Feed,
    id: &str,
    source: &str,
    limit: usize,
    sequence: u64,
    mut digest: impl FnMut(&str) -> StoreResult<(String, u64, Vec<String>)>,
) -> Imported {
    let mut hosts: Vec<String> = Vec::new();
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for item in feed.items.iter().take(limit) {
        let title = if item.title.is_empty() {
            item.url.clone()
        } else {
            item.title.clone()
        };
        if item.url.is_empty() {
            skipped.push(format!("{title}: no audio enclosure"));
            continue;
        }
        let url = match HttpsUrl::parse(&item.url) {
            Ok(url) => url,
            Err(message) => {
                skipped.push(format!(
                    "{title}: enclosure {} refused: {message}",
                    item.url
                ));
                continue;
            }
        };
        let (sha256, bytes, passed) = match &item.sha256 {
            Some(sha256) => (sha256.clone(), item.bytes, Vec::new()),
            None => match digest(&item.url) {
                Ok((sha256, bytes, passed)) => (sha256, Some(bytes), passed),
                Err(error) => {
                    skipped.push(format!("{title}: {error}"));
                    continue;
                }
            },
        };
        for host in std::iter::once(url.host().to_owned()).chain(passed) {
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        let key = if item.guid.is_empty() {
            &item.url
        } else {
            &item.guid
        };
        let mut entry_id = format!("ep-{}", &sha256_hex(key.as_bytes())[..12]);
        while ids.contains(&entry_id) {
            entry_id.push('x');
        }
        ids.push(entry_id.clone());
        let mut media = json!({"url": item.url, "sha256": sha256});
        if let Some(bytes) = bytes {
            media["bytes"] = bytes.into();
        }
        if let Some(ms) = item.duration_ms {
            media["duration_ms"] = ms.into();
        }
        if let Some(format) = &item.format {
            media["format"] = format.clone().into();
        }
        let mut entry = json!({
            "kind": "recording",
            "id": entry_id,
            "title": {"und": title},
            "media": media,
        });
        if let Some(surah) = surah_in_title(&title) {
            entry["surah"] = surah.into();
        }
        items.push(entry);
    }
    let publisher = if feed.author.is_empty() {
        feed.title.clone()
    } else {
        feed.author.clone()
    };
    let mut root = json!({
        "schema": "saleh.catalog/1",
        "id": id,
        "title": {"und": feed.title},
        "description": {"und": format!("Imported from {source}")},
        "publisher": {"name": publisher},
        "sequence": sequence,
        "media_hosts": hosts,
        "items": items,
    });
    if HttpsUrl::parse(&feed.link).is_ok() {
        root["publisher"]["url"] = feed.link.clone().into();
    }
    Imported {
        catalog: root,
        skipped,
    }
}

/// Download `url` once to compute its SHA-256 without keeping it. Redirects
/// may only lead to other HTTPS URLs; their hosts are returned.
pub(crate) fn download_digest(url: &str) -> StoreResult<(String, u64, Vec<String>)> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .into();
    let mut current = url.to_owned();
    let mut hosts = Vec::new();
    for _ in 0..6 {
        let parsed = HttpsUrl::parse(&current)?;
        let mut response = agent
            .get(&current)
            .call()
            .map_err(|e| format!("cannot download {current}: {e}"))?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| format!("{current} redirects without a location"))?;
            current = if location.starts_with('/') && !location.starts_with("//") {
                format!("https://{}{location}", parsed.host())
            } else {
                location.to_owned()
            };
            let next = HttpsUrl::parse(&current)
                .map_err(|m| format!("{url} redirects to {current}: {m}"))?;
            hosts.push(next.host().to_owned());
            continue;
        }
        if !status.is_success() {
            return Err(format!("cannot download {current}: HTTP {}", status.as_u16()).into());
        }
        let mut hasher = Sha256::new();
        let mut reader = response
            .body_mut()
            .as_reader()
            .take(MAX_ENCLOSURE_BYTES + 1);
        let mut total = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = reader
                .read(&mut chunk)
                .map_err(|e| format!("cannot download {current}: {e}"))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            hasher.update(&chunk[..n]);
        }
        if total > MAX_ENCLOSURE_BYTES {
            return Err(format!("{url} is larger than {MAX_ENCLOSURE_BYTES} bytes").into());
        }
        return Ok((hex(&hasher.finalize()), total, hosts));
    }
    Err(format!("{url} redirects too many times").into())
}

/// The largest feed Saleh reads.
const MAX_FEED_BYTES: u64 = 16 * 1024 * 1024;

/// Read a feed from an HTTPS URL, or from a local file.
pub(crate) fn read_feed(source: &str, offline: bool) -> StoreResult<Vec<u8>> {
    if !source.contains("://") {
        return std::fs::read(source).map_err(|e| format!("cannot open {source}: {e}").into());
    }
    HttpsUrl::parse(source).map_err(|e| format!("{source}: {e}"))?;
    if offline {
        return Err(
            "reading a feed from the network needs a connection; run without --offline".into(),
        );
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(5)
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into();
    let mut response = agent
        .get(source)
        .call()
        .map_err(|e| format!("cannot download {source}: {e}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_FEED_BYTES)
        .read_to_vec()
        .map_err(|e| format!("cannot download {source}: {e}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:podcast="https://podcastindex.org/namespace/1.0">
<channel>
  <title>Tilawah &amp; Kajian</title>
  <link>https://example.org/feed</link>
  <language>id</language>
  <itunes:author>Example reciter</itunes:author>
  <item>
    <title>Surah 18 Al-Kahf</title>
    <guid>kahf-2026</guid>
    <enclosure url="https://media.example.org/018.mp3" length="3145728" type="audio/mpeg"/>
    <itunes:duration>01:02:03</itunes:duration>
    <podcast:integrity type="sri" value="sha256-mSNRuCRRwJmdRKVf0Fo9ZbUr8NfD4cvwCCxSaKNfthM="/>
  </item>
  <item>
    <title><![CDATA[001 Al-Fatihah]]></title>
    <guid>fatihah</guid>
    <enclosure url="https://cdn.example.net/001.mp3" length="0" type="audio/mpeg"/>
  </item>
  <item>
    <title>Old episode</title>
    <enclosure url="http://insecure.example.org/old.mp3" type="audio/mpeg"/>
  </item>
  <item>
    <title>Notes only</title>
  </item>
</channel>
</rss>"#;

    #[test]
    fn reads_channel_and_items_from_a_feed() {
        let feed = parse(FEED.as_bytes()).unwrap();
        assert_eq!(feed.title, "Tilawah & Kajian");
        assert_eq!(feed.author, "Example reciter");
        assert_eq!(feed.items.len(), 4);
        let first = &feed.items[0];
        assert_eq!(first.url, "https://media.example.org/018.mp3");
        assert_eq!(first.bytes, Some(3_145_728));
        assert_eq!(first.duration_ms, Some(3_723_000));
        assert_eq!(first.format.as_deref(), Some("mp3"));
        assert_eq!(
            first.sha256.as_deref(),
            Some("992351b82451c0999d44a55fd05a3d65b52bf0d7c3e1cbf0082c5268a35fb613")
        );
        assert_eq!(feed.items[1].title, "001 Al-Fatihah");
        assert_eq!(feed.items[1].bytes, None);
    }

    #[test]
    fn finds_surah_numbers_in_titles() {
        assert_eq!(surah_in_title("Surah 18 Al-Kahf"), Some(18));
        assert_eq!(surah_in_title("QS. 36 Yasin"), Some(36));
        assert_eq!(surah_in_title("001 Al-Fatihah"), Some(1));
        assert_eq!(surah_in_title("Episode 200"), None);
        assert_eq!(surah_in_title("Surah 115"), None);
        assert_eq!(surah_in_title("2026 recap"), None);
    }

    #[test]
    fn builds_a_catalog_and_refuses_insecure_enclosures() {
        let feed = parse(FEED.as_bytes()).unwrap();
        let mut asked = Vec::new();
        let imported = catalog(
            &feed,
            "tilawah",
            "https://example.org/feed.xml",
            50,
            7,
            |url| {
                asked.push(url.to_owned());
                Ok(("ab".repeat(32), 1000, vec!["files.example.net".into()]))
            },
        );
        assert_eq!(asked, ["https://cdn.example.net/001.mp3"]);
        let root = &imported.catalog;
        assert_eq!(root["id"], "tilawah");
        assert_eq!(root["sequence"], 7);
        assert_eq!(
            root["media_hosts"],
            json!(["media.example.org", "cdn.example.net", "files.example.net"])
        );
        let items = root["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["surah"], 18);
        assert_eq!(items[0]["media"]["duration_ms"], 3_723_000);
        assert_eq!(items[1]["surah"], 1);
        assert_eq!(items[1]["media"]["bytes"], 1000);
        assert_eq!(imported.skipped.len(), 2);
        assert!(imported.skipped[0].contains("http://insecure.example.org/old.mp3 refused"));
        assert!(imported.skipped[1].contains("no audio enclosure"));

        let text = serde_json::to_vec(root).unwrap();
        let parsed = saleh_catalog::parse_root(&text).unwrap();
        assert_eq!(parsed.items.len(), 2);
    }

    #[test]
    fn makes_catalog_ids() {
        assert_eq!(slug("Tilawah & Kajian!"), "tilawah-kajian");
        assert_eq!(slug("  ---  "), "");
        assert_eq!(slug(&"a".repeat(80)).len(), 64);
    }
}
