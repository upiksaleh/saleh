//! Media sources of catalog entries: a provider adapter, a direct file, or
//! one file per surah under a common base.

use saleh_quran::SurahId;
use thiserror::Error;

use crate::model::{Entry, Files, Permission, Rights};
use crate::parse::Catalog;
use crate::url::{HttpsUrl, host_allowed};

/// What playing an entry needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Play {
    /// Ask the provider's adapter for a fresh URL at play time. The recording
    /// keeps the provider's identity (provider, code, surah).
    Provider {
        provider: String,
        code: String,
        surah: SurahId,
    },
    /// A direct HTTPS audio file.
    Media(MediaFile),
}

/// A direct audio file and the identity under which listening is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaFile {
    pub url: HttpsUrl,
    /// SHA-256 of the file, the asset revision when known.
    pub sha256: Option<String>,
    pub bytes: Option<u64>,
    pub duration_ms: Option<u64>,
    /// `<catalog id>:<entry id>`.
    pub item: String,
    pub surah: Option<SurahId>,
}

/// A step of a playlist: an entry in this or another catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub catalog: Option<String>,
    pub entry: String,
    pub surahs: Vec<SurahId>,
}

#[derive(Debug, Error, PartialEq)]
pub enum SourceError {
    #[error("catalog {catalog} has no entry {entry}")]
    NoSuchEntry { catalog: String, entry: String },
    #[error("{entry} is a {kind} entry and cannot be played")]
    NotPlayable { entry: String, kind: &'static str },
    #[error("{entry} has several surahs; choose one with --surah")]
    NeedsSurah { entry: String },
    #[error("{entry} does not include surah {surah}")]
    OutsideCoverage { entry: String, surah: u8 },
    #[error("the publisher does not allow streaming {entry}")]
    StreamForbidden { entry: String },
    #[error("media URL {url} is not allowed: {reason}")]
    Media { url: String, reason: String },
}

/// Check a media URL: HTTPS, no credentials or fragment, and a host from
/// the catalog's `media_hosts` (a domain or one of its subdomains). Use it
/// again for every redirect target.
pub fn media_uri(url: &str, media_hosts: &[String]) -> Result<HttpsUrl, SourceError> {
    let reject = |reason: &str| SourceError::Media {
        url: url.to_owned(),
        reason: reason.to_owned(),
    };
    let parsed = HttpsUrl::parse(url).map_err(reject)?;
    if !host_allowed(parsed.host(), media_hosts) {
        return Err(reject("its host is not one of the catalog's media hosts"));
    }
    Ok(parsed)
}

fn check_rights(entry: &str, rights: &Rights) -> Result<(), SourceError> {
    if rights.stream == Permission::Forbidden {
        return Err(SourceError::StreamForbidden {
            entry: entry.to_owned(),
        });
    }
    Ok(())
}

/// Resolve what playing `entry` (one `surah` of it, for recitations) needs.
pub fn resolve(
    catalog: &Catalog,
    entry: &str,
    surah: Option<SurahId>,
) -> Result<Play, SourceError> {
    let root = &catalog.root;
    let found = catalog
        .entry(entry)
        .ok_or_else(|| SourceError::NoSuchEntry {
            catalog: root.id.clone(),
            entry: entry.to_owned(),
        })?;
    let item = format!("{}:{}", root.id, entry);
    match found {
        Entry::Recitation(set) => {
            check_rights(entry, &set.rights)?;
            let surah = match surah {
                Some(surah) => surah,
                None => match set.surahs.surahs() {
                    [only] => *only,
                    _ => {
                        return Err(SourceError::NeedsSurah {
                            entry: entry.to_owned(),
                        });
                    }
                },
            };
            if !set.surahs.contains(surah) {
                return Err(SourceError::OutsideCoverage {
                    entry: entry.to_owned(),
                    surah: surah.number(),
                });
            }
            if let Some(source) = &set.source {
                return Ok(Play::Provider {
                    provider: source.provider.clone(),
                    code: source.code.clone(),
                    surah,
                });
            }
            let files = set.files.as_ref().ok_or_else(|| SourceError::NotPlayable {
                entry: entry.to_owned(),
                kind: "recitation",
            })?;
            file_for(files, surah, &root.media_hosts, item)
        }
        Entry::Recording(recording) => {
            check_rights(entry, &recording.rights)?;
            let url = media_uri(&recording.media.url, &root.media_hosts)?;
            let surah = recording
                .surah
                .and_then(|n| SurahId::try_from(n).ok())
                .or_else(|| recording.verses.map(|span| span.first.surah()));
            Ok(Play::Media(MediaFile {
                url,
                sha256: Some(recording.media.sha256.clone()),
                bytes: recording.media.bytes,
                duration_ms: recording.media.duration_ms,
                item,
                surah,
            }))
        }
        other => Err(SourceError::NotPlayable {
            entry: entry.to_owned(),
            kind: other.kind(),
        }),
    }
}

fn file_for(
    files: &Files,
    surah: SurahId,
    media_hosts: &[String],
    item: String,
) -> Result<Play, SourceError> {
    let number = surah.number();
    let name = match files.by_surah.get(&number.to_string()) {
        Some(name) => Some(name.clone()),
        None => files
            .pattern
            .as_deref()
            .and_then(|p| fill_pattern(p, number)),
    };
    let name = name.ok_or_else(|| SourceError::OutsideCoverage {
        entry: item.clone(),
        surah: number,
    })?;
    let base = media_uri(&files.base, media_hosts)?;
    let url = base.join(&name).map_err(|reason| SourceError::Media {
        url: format!("{}{name}", files.base),
        reason: reason.to_owned(),
    })?;
    let url = media_uri(url.as_str(), media_hosts)?;
    let asset = files.assets.get(&number.to_string());
    Ok(Play::Media(MediaFile {
        url,
        sha256: asset.and_then(|a| a.sha256.clone()),
        bytes: asset.and_then(|a| a.bytes),
        duration_ms: asset.and_then(|a| a.duration_ms),
        item,
        surah: Some(surah),
    }))
}

/// The steps of a collection, or `None` when `entry` is not one.
pub fn playlist(catalog: &Catalog, entry: &str) -> Option<Vec<Step>> {
    let Some(Entry::Collection(collection)) = catalog.entry(entry) else {
        return None;
    };
    Some(
        collection
            .entries
            .iter()
            .map(|step| Step {
                catalog: step.catalog.clone(),
                entry: step.reference.clone(),
                surahs: step
                    .surahs
                    .as_ref()
                    .map(|s| s.surahs().to_vec())
                    .unwrap_or_default(),
            })
            .collect(),
    )
}

/// Fill `{surah}` or `{surah:0N}` in a file pattern, e.g. `{surah:03}.mp3` to `001.mp3`.
pub fn fill_pattern(pattern: &str, surah: u8) -> Option<String> {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}')? + start;
        let width = match &rest[start + 1..end] {
            "surah" => 0,
            spec => {
                let digits = spec.strip_prefix("surah:0")?;
                let width: usize = digits.parse().ok()?;
                if !(1..=3).contains(&width) {
                    return None;
                }
                width
            }
        };
        out.push_str(&format!("{surah:0width$}"));
        rest = &rest[end + 1..];
    }
    if rest.contains('}') {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_surah_patterns() {
        assert_eq!(fill_pattern("{surah:03}.mp3", 1).unwrap(), "001.mp3");
        assert_eq!(fill_pattern("s{surah}/a.mp3", 114).unwrap(), "s114/a.mp3");
        assert!(fill_pattern("{reciter}.mp3", 1).is_none());
        assert!(fill_pattern("{surah:09}.mp3", 1).is_none());
    }
}
