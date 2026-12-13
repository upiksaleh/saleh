//! Types of a `saleh.catalog/1` document.

use std::collections::BTreeMap;
use std::fmt;

use saleh_quran::{SurahId, VerseNumbering, VerseRef};
use serde::{Deserialize, Serialize};

use crate::text::Text;

/// The schema name and major version this crate reads.
pub const SCHEMA: &str = "saleh.catalog/1";

/// Catalog metadata from the root file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Root {
    pub schema: String,
    pub id: String,
    pub title: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    pub publisher: Publisher,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    pub sequence: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(default)]
    pub media_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirrors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Publisher {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
}

/// A shard file listed by the root with its digest and size.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: Text,
    pub href: String,
    pub sha256: String,
    pub bytes: u64,
}

/// One catalog entry. Entries of other kinds are skipped when reading.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Recitation(Recitation),
    Recording(Recording),
    Collection(Collection),
    Verses(VerseList),
    Edition(Edition),
    Link(Link),
}

pub(crate) const KINDS: [&str; 6] = [
    "recitation",
    "recording",
    "collection",
    "verses",
    "edition",
    "link",
];

impl Entry {
    pub fn id(&self) -> &str {
        match self {
            Self::Recitation(e) => &e.id,
            Self::Recording(e) => &e.id,
            Self::Collection(e) => &e.id,
            Self::Verses(e) => &e.id,
            Self::Edition(e) => &e.id,
            Self::Link(e) => &e.id,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Recitation(_) => "recitation",
            Self::Recording(_) => "recording",
            Self::Collection(_) => "collection",
            Self::Verses(_) => "verses",
            Self::Edition(_) => "edition",
            Self::Link(_) => "link",
        }
    }

    /// The name to show for this entry in `language`.
    pub fn title(&self, language: &str) -> String {
        let text = match self {
            Self::Recitation(e) => e
                .title
                .as_ref()
                .filter(|t| !t.is_empty())
                .unwrap_or(&e.reciter.name),
            Self::Recording(e) => &e.title,
            Self::Collection(e) => &e.title,
            Self::Verses(e) => &e.title,
            Self::Edition(e) => {
                return e
                    .title
                    .as_ref()
                    .map_or(e.id.clone(), |t| t.get(language).to_owned());
            }
            Self::Link(e) => &e.title,
        };
        text.get(language).to_owned()
    }

    pub(crate) fn texts_mut(&mut self) -> Vec<&mut Text> {
        let mut out = Vec::new();
        match self {
            Self::Recitation(e) => {
                out.push(&mut e.reciter.name);
                out.extend(e.title.as_mut());
            }
            Self::Recording(e) => {
                out.push(&mut e.title);
                out.extend(e.reciter.as_mut().map(|r| &mut r.name));
            }
            Self::Collection(e) => {
                out.push(&mut e.title);
                out.extend(e.description.as_mut());
            }
            Self::Verses(e) => out.push(&mut e.title),
            Self::Edition(e) => out.extend(e.title.as_mut()),
            Self::Link(e) => out.push(&mut e.title),
        }
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reciter {
    pub name: Text,
}

/// A set of full-surah recitations by one reciter.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recitation {
    pub id: String,
    pub reciter: Reciter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Text>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riwayah: Option<String>,
    #[serde(default)]
    pub numbering: Numbering,
    pub surahs: SurahSet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ProviderSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Files>,
    #[serde(default)]
    pub rights: Rights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Attribution>,
}

/// Media resolved by a provider adapter at play time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderSource {
    pub provider: String,
    pub code: String,
}

/// One file per surah under a common HTTPS base.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Files {
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_surah: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assets: BTreeMap<String, Asset>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Asset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// One audio file with its digest.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    pub url: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileRef {
    pub href: String,
    pub sha256: String,
}

/// A single recording, such as a passage or one surah.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recording {
    pub id: String,
    pub title: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reciter: Option<Reciter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riwayah: Option<String>,
    #[serde(default)]
    pub numbering: Numbering,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verses: Option<VerseSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surah: Option<u16>,
    pub media: Media,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timings: Option<FileRef>,
    #[serde(default)]
    pub rights: Rights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Attribution>,
}

/// An ordered playlist of entries from this or another installed catalog.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub title: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    pub entries: Vec<CollectionEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CollectionEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surahs: Option<SurahSet>,
}

/// A reading list of verse ranges.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerseList {
    pub id: String,
    pub title: Text,
    #[serde(default)]
    pub numbering: Numbering,
    pub entries: Vec<VerseNote>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerseNote {
    pub range: VerseSpan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Text>,
}

/// A text edition package: an uncompressed tar archive holding the edition's
/// `manifest.json` and `verses.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edition {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Text>,
    #[serde(rename = "type")]
    pub edition_type: String,
    pub language: String,
    pub package: Package,
    #[serde(default)]
    pub rights: Rights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Attribution>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Package {
    /// The archive, on one of the catalog's media hosts.
    pub url: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// A link to another catalog or an official page, without loading it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    pub title: Text,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
}

/// Whether the publisher allows an action.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Allowed,
    Forbidden,
    #[default]
    Unknown,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Forbidden => "forbidden",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Rights {
    #[serde(default)]
    pub stream: Permission,
    #[serde(default)]
    pub download: Permission,
    #[serde(default)]
    pub redistribute: Permission,
    #[serde(default)]
    pub read: Permission,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Attribution {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// Verse numbering of an entry. Only Kufan numbering is known so far.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Numbering {
    #[default]
    Kufan,
}

impl From<Numbering> for VerseNumbering {
    fn from(value: Numbering) -> Self {
        match value {
            Numbering::Kufan => VerseNumbering::Kufan,
        }
    }
}

/// Surahs covered by an entry, written as `1-114` or `1,36,78-114`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SurahSet(Vec<SurahId>);

impl SurahSet {
    pub fn all() -> Self {
        Self((1..=114).map(|n| SurahId::try_from(n).unwrap()).collect())
    }

    pub fn contains(&self, surah: SurahId) -> bool {
        self.0.binary_search(&surah).is_ok()
    }

    pub fn surahs(&self) -> &[SurahId] {
        &self.0
    }

    pub fn is_subset(&self, other: &Self) -> bool {
        self.0.iter().all(|s| other.contains(*s))
    }
}

impl TryFrom<String> for SurahSet {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl std::str::FromStr for SurahSet {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid =
            || format!("invalid surah list {value:?} (expected e.g. 1-114 or 1,36,78-114)");
        let number = |s: &str| -> Result<u16, String> {
            let n: u16 = s.trim().parse().map_err(|_| invalid())?;
            SurahId::try_from(n).map(|_| n).map_err(|e| e.to_string())
        };
        let mut surahs = Vec::new();
        for part in value.split(',') {
            let (first, last) = match part.split_once('-') {
                Some((a, b)) => (number(a)?, number(b)?),
                None => {
                    let n = number(part)?;
                    (n, n)
                }
            };
            if first > last {
                return Err(invalid());
            }
            surahs.extend((first..=last).map(|n| SurahId::try_from(n).unwrap()));
        }
        surahs.sort_unstable();
        if surahs.windows(2).any(|w| w[0] == w[1]) {
            return Err(format!("surah list {value:?} repeats a surah"));
        }
        Ok(Self(surahs))
    }
}

impl From<SurahSet> for String {
    fn from(value: SurahSet) -> Self {
        value.to_string()
    }
}

impl fmt::Display for SurahSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        let mut i = 0;
        while i < self.0.len() {
            let start = self.0[i].number();
            let mut end = start;
            while i + 1 < self.0.len() && self.0[i + 1].number() == end + 1 {
                i += 1;
                end += 1;
            }
            parts.push(if start == end {
                start.to_string()
            } else {
                format!("{start}-{end}")
            });
            i += 1;
        }
        f.write_str(&parts.join(","))
    }
}

/// A verse range within one surah, written as `2:255` or `2:255-257`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VerseSpan {
    pub first: VerseRef,
    pub last: VerseRef,
}

impl VerseSpan {
    pub fn surah(&self) -> SurahId {
        self.first.surah()
    }
}

impl TryFrom<String> for VerseSpan {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let invalid =
            || format!("invalid verse range {value:?} (expected e.g. 2:255 or 2:255-257)");
        let (surah, ayahs) = value.split_once(':').ok_or_else(invalid)?;
        let surah: u16 = surah.parse().map_err(|_| invalid())?;
        let surah = SurahId::try_from(surah).map_err(|e| e.to_string())?;
        let (first, last) = match ayahs.split_once('-') {
            Some((a, b)) => (a, b),
            None => (ayahs, ayahs),
        };
        let ayah = |s: &str| -> Result<VerseRef, String> {
            let n: u16 = s.parse().map_err(|_| invalid())?;
            VerseRef::new(VerseNumbering::Kufan, surah, n).map_err(|e| e.to_string())
        };
        let (first, last) = (ayah(first)?, ayah(last)?);
        if first.ayah() > last.ayah() {
            return Err(invalid());
        }
        Ok(Self { first, last })
    }
}

impl From<VerseSpan> for String {
    fn from(value: VerseSpan) -> Self {
        value.to_string()
    }
}

impl fmt::Display for VerseSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.first == self.last {
            write!(f, "{}:{}", self.surah(), self.first.ayah())
        } else {
            write!(
                f,
                "{}:{}-{}",
                self.surah(),
                self.first.ayah(),
                self.last.ayah()
            )
        }
    }
}

/// An RFC 3339 time such as `2026-12-13T03:00:00Z`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Timestamp {
    text: String,
    unix: i64,
}

impl Timestamp {
    pub fn unix_seconds(&self) -> i64 {
        self.unix
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Format seconds since 1970 as UTC, e.g. `2026-12-13T03:00:00Z`.
    pub fn from_unix(unix: i64) -> Self {
        let days = unix.div_euclid(86_400);
        let secs = unix.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        Self {
            text: format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
                secs / 3600,
                secs / 60 % 60,
                secs % 60
            ),
            unix,
        }
    }
}

impl TryFrom<String> for Timestamp {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let unix = parse_rfc3339(&text).ok_or_else(|| {
            format!("invalid time {text:?} (expected RFC 3339, e.g. 2026-12-13T03:00:00Z)")
        })?;
        Ok(Self { text, unix })
    }
}

impl From<Timestamp> for String {
    fn from(value: Timestamp) -> Self {
        value.text
    }
}

fn parse_rfc3339(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(r)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let r = rest.as_bytes();
            if r.len() != 6 || r[3] != b':' {
                return None;
            }
            let h: i64 = rest[1..3].parse().ok()?;
            let m: i64 = rest[4..6].parse().ok()?;
            if h > 23 || m > 59 {
                return None;
            }
            sign * (h * 3600 + m * 60)
        }
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&month)
        || day < 1
        || day > month_days[(month - 1) as usize]
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

// Howard Hinnant's civil calendar algorithms.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_surah_lists_and_writes_them_compactly() {
        let set: SurahSet = "114,1,78-113".parse().unwrap();
        assert_eq!(set.surahs().len(), 38);
        assert_eq!(set.to_string(), "1,78-114");
        assert_eq!(SurahSet::all().to_string(), "1-114");
    }

    #[test]
    fn rejects_bad_surah_lists() {
        for bad in ["0", "115", "5-3", "1,1", "a", ""] {
            assert!(bad.parse::<SurahSet>().is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_verse_ranges_within_kufan_limits() {
        let span = VerseSpan::try_from("2:255-257".to_owned()).unwrap();
        assert_eq!(span.to_string(), "2:255-257");
        assert!(VerseSpan::try_from("1:8".to_owned()).is_err());
        assert!(VerseSpan::try_from("2:257-255".to_owned()).is_err());
    }

    #[test]
    fn parses_rfc3339_times() {
        let t = Timestamp::try_from("2026-12-13T03:00:00Z".to_owned()).unwrap();
        assert_eq!(t.unix_seconds(), 1_797_130_800);
        let offset = Timestamp::try_from("2026-12-13T10:00:00.5+07:00".to_owned()).unwrap();
        assert_eq!(offset.unix_seconds(), 1_797_130_800);
        assert_eq!(
            Timestamp::from_unix(1_797_130_800).as_str(),
            "2026-12-13T03:00:00Z"
        );
        for bad in [
            "2026-13-01T00:00:00Z",
            "2026-02-30T00:00:00Z",
            "yesterday",
            "2026-12-13 03:00:00",
        ] {
            assert!(Timestamp::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }
}
