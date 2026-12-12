//! Search MP3Quran v4 and resolve a full-surah recording by permanent code.
use std::collections::HashSet;
use std::time::Duration;

pub use saleh_quran::SurahId;
use serde::{Deserialize, de::DeserializeOwned};
use thiserror::Error;
use ureq::{Agent, http::Uri};

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("MP3Quran {route}: {source}")]
    Request {
        route: String,
        source: Box<ureq::Error>,
    },
    #[error("invalid MP3Quran response for {route}: {source}")]
    Decode {
        route: String,
        source: serde_json::Error,
    },
    #[error("invalid {0}")]
    Invalid(&'static str),
    #[error("{code} has no recording for surah {surah}")]
    OutsideCoverage { code: String, surah: SurahId },
}

type Result<T> = std::result::Result<T, CatalogError>;

#[derive(Debug, Deserialize)]
pub struct Reciter {
    pub code: String,
    pub name: String,
}

#[derive(Debug)]
pub struct Recitation {
    pub code: String,
    pub reciter: Reciter,
    pub style: String,
    pub riwayahs: Vec<String>,
    pub surahs: Vec<SurahId>,
}

/// The stable item identity consists of the provider, recitation code and surah.
/// Resolve the original URL again for each new streaming session.
#[derive(Debug)]
pub struct Recording {
    pub recitation: Recitation,
    pub surah: SurahId,
    pub url: Uri,
    /// Measurements of the original file, when provided by MP3Quran.
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}
#[derive(Deserialize)]
struct Named {
    name: String,
}
#[derive(Deserialize)]
struct Coverage {
    surahs: Vec<u16>,
}
#[derive(Deserialize)]
struct Set {
    code: Option<String>,
    reciter: Reciter,
    style: String,
    riwayahs: Vec<Named>,
    coverage: Coverage,
}
#[derive(Deserialize)]
struct Track {
    surah: u16,
    files: Files,
}
#[derive(Deserialize)]
struct Files {
    original: Option<FileInfo>,
}
#[derive(Deserialize)]
struct FileInfo {
    url: String,
    bytes: Option<u64>,
    sha256: Option<String>,
}

fn reciter_code(code: &str) -> bool {
    !code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn owner(code: &str) -> Result<&str> {
    let (reciter, counter) = code.split_once("/r").ok_or(CatalogError::Invalid(
        "recitation code (expected RECITER/rNUMBER)",
    ))?;
    if !reciter_code(reciter) || counter.is_empty() || !counter.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(CatalogError::Invalid(
            "recitation code (expected RECITER/rNUMBER)",
        ));
    }
    Ok(reciter)
}

impl Set {
    fn into_recitation(self, code: String, reciter: &str) -> Result<Recitation> {
        if owner(&code)? != reciter
            || self.reciter.code != reciter
            || self.reciter.name.trim().is_empty()
        {
            return Err(CatalogError::Invalid(
                "recitation identity in MP3Quran response",
            ));
        }
        let mut surahs = self
            .coverage
            .surahs
            .into_iter()
            .map(SurahId::try_from)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| CatalogError::Invalid("surah coverage"))?;
        surahs.sort_unstable();
        if surahs.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(CatalogError::Invalid("duplicate surah in coverage"));
        }
        Ok(Recitation {
            code,
            reciter: self.reciter,
            style: self.style,
            riwayahs: self.riwayahs.into_iter().map(|r| r.name).collect(),
            surahs,
        })
    }
}

pub struct Mp3Quran {
    agent: Agent,
    endpoint: String,
    language: String,
}

impl Default for Mp3Quran {
    fn default() -> Self {
        Self::new("en")
    }
}

impl Mp3Quran {
    /// Request localized display names using a BCP 47 language tag.
    pub fn new(language: &str) -> Self {
        Self::with_agent(
            language,
            Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(20)))
                .max_redirects(0)
                .build()
                .into(),
        )
    }

    /// Request localized display names using a caller-configured HTTP agent.
    pub fn with_agent(language: &str, agent: Agent) -> Self {
        Self {
            language: language.to_owned(),
            agent,
            endpoint: "https://api.mp3quran.net/v4".into(),
        }
    }

    fn get<T: DeserializeOwned>(&self, route: &str, params: &[(&str, &str)]) -> Result<T> {
        let mut request = self
            .agent
            .get(format!("{}/{route}", self.endpoint))
            .header("Accept-Language", &self.language);
        for (key, value) in params {
            request = request.query(*key, *value);
        }
        let http_error = |e| CatalogError::Request {
            route: route.into(),
            source: Box::new(e),
        };
        let mut response = request.call().map_err(http_error)?;
        if !response.status().is_success() {
            return Err(http_error(ureq::Error::StatusCode(
                response.status().as_u16(),
            )));
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_to_vec()
            .map_err(http_error)?;
        serde_json::from_slice::<Envelope<T>>(&body)
            .map(|r| r.data)
            .map_err(|source| CatalogError::Decode {
                route: route.into(),
                source,
            })
    }

    pub fn reciters(&self, query: Option<&str>) -> Result<Vec<Reciter>> {
        let mut params = vec![("all", "true")];
        if let Some(query) = query {
            params.push(("q", query));
        }
        let hits: Vec<Reciter> = self.get("reciters", &params)?;
        let mut codes = HashSet::new();
        for hit in &hits {
            if !reciter_code(&hit.code) || hit.name.trim().is_empty() || !codes.insert(&hit.code) {
                return Err(CatalogError::Invalid(
                    "reciter identity in MP3Quran response",
                ));
            }
        }
        Ok(hits)
    }

    pub fn recitations(&self, reciter: &str, surah: Option<SurahId>) -> Result<Vec<Recitation>> {
        if !reciter_code(reciter) {
            return Err(CatalogError::Invalid("reciter code"));
        }
        let sets: Vec<Set> = self.get("recitations", &[("all", "true"), ("reciter", reciter)])?;
        let mut result = Vec::new();
        let mut codes = HashSet::new();
        for mut set in sets {
            // v4 permits null for recordings without a permanent code.
            let Some(code) = set.code.take() else {
                continue;
            };
            if !codes.insert(code.clone()) {
                return Err(CatalogError::Invalid("duplicate recitation code"));
            }
            let set = set.into_recitation(code, reciter)?;
            if surah.is_none_or(|s| set.surahs.contains(&s)) {
                result.push(set);
            }
        }
        Ok(result)
    }

    pub fn resolve(&self, code: &str, surah: SurahId) -> Result<Recording> {
        let reciter = owner(code)?;
        let path = format!("recitations/{code}");
        let set: Set = self.get(&path, &[])?;
        if set.code.as_deref() != Some(code) {
            return Err(CatalogError::Invalid("MP3Quran set for requested code"));
        }
        let recitation = set.into_recitation(code.into(), reciter)?;
        if !recitation.surahs.contains(&surah) {
            return Err(CatalogError::OutsideCoverage {
                code: code.into(),
                surah,
            });
        }
        let track: Track = self.get(&format!("{path}/surahs/{surah}"), &[])?;
        if track.surah != u16::from(surah.number()) {
            return Err(CatalogError::Invalid("MP3Quran track for requested surah"));
        }
        let file = track
            .files
            .original
            .ok_or(CatalogError::Invalid("MP3Quran original audio file"))?;
        let url = media_uri(&file.url)?;
        if file.bytes == Some(0)
            || file
                .sha256
                .as_ref()
                .is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(CatalogError::Invalid("original audio measurements"));
        }
        Ok(Recording {
            bytes: file.bytes,
            sha256: file.sha256.map(|s| s.to_ascii_lowercase()),
            recitation,
            surah,
            url,
        })
    }
}

/// Validate a provider audio link, including a media redirect destination.
pub fn media_uri(value: &str) -> Result<Uri> {
    let invalid = || CatalogError::Invalid("MP3Quran HTTPS media URL");
    let uri = value.parse::<Uri>().map_err(|_| invalid())?;
    let authority = uri.authority().ok_or_else(invalid)?;
    let host = authority
        .as_str()
        .strip_suffix(":443")
        .unwrap_or(authority.as_str());
    if uri.scheme_str() != Some("https")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        || !(host == "mp3quran.net" || host.ends_with(".mp3quran.net"))
        || value.contains(['\\', '#'])
    {
        return Err(invalid());
    }
    Ok(uri)
}

#[cfg(test)]
mod tests;
