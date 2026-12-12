//! Open and read a Quran edition supplied by the caller.

use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub use saleh_quran::{ReferenceError, SurahId, VerseNumbering, VerseRef};

/// The kind of text contained in an edition package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditionKind {
    ArabicText,
    Translation,
}

impl EditionKind {
    /// Returns the kind as written in the package manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArabicText => "arabic_text",
            Self::Translation => "translation",
        }
    }
}

/// The source and copyright information accompanying an edition.
#[derive(Debug, Deserialize, Serialize)]
pub struct Attribution {
    pub publisher: String,
    pub source_url: String,
    pub license_url: String,
    pub notice: String,
}

/// The identity, revision, and provenance of an open edition.
#[derive(Debug)]
pub struct Edition {
    pub provider: String,
    pub id: String,
    pub revision: String,
    pub language: String,
    pub numbering: VerseNumbering,
    pub attribution: Attribution,
}

#[derive(Debug)]
pub struct Verse {
    reference: VerseRef,
    text: String,
    footnotes: Option<String>,
}

impl Verse {
    pub fn reference(&self) -> VerseRef {
        self.reference
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The source's footnotes for this verse, including their line breaks.
    pub fn footnotes(&self) -> Option<&str> {
        self.footnotes.as_deref()
    }
}

#[derive(Debug)]
pub struct Surah {
    verses: Vec<Verse>,
}

impl Surah {
    /// Returns verses in source order.
    pub fn verses(&self) -> &[Verse] {
        &self.verses
    }
}

#[derive(Debug, Error)]
pub enum ReaderError {
    #[error("cannot read {path}: {source}")]
    Open { path: PathBuf, source: io::Error },
    #[error("invalid JSON in {path}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("unsupported edition schema version {version}")]
    UnsupportedSchema { version: u32 },
    #[error("unsupported verse numbering {numbering:?}")]
    UnsupportedNumbering { numbering: String },
    #[error("invalid edition metadata in {field}")]
    InvalidMetadata { field: &'static str },
    #[error("{path} does not match the edition's SHA-256 digest")]
    DigestMismatch { path: PathBuf },
    #[error(transparent)]
    InvalidReference(#[from] ReferenceError),
    #[error("surah {surah} is not covered by this edition")]
    SurahUnavailable { surah: SurahId },
    #[error("verse numbering does not match the edition")]
    NumberingMismatch,
    #[error("edition is missing ayah {surah}:{ayah}")]
    MissingVerse { surah: SurahId, ayah: u16 },
    #[error("expected ayah {surah}:{ayah}, found {found_surah}:{found_ayah}")]
    UnexpectedVerse {
        surah: SurahId,
        ayah: u16,
        found_surah: u16,
        found_ayah: u16,
    },
    #[error("edition contains ayah {surah}:{ayah} beyond its declared coverage")]
    ExtraVerse { surah: u16, ayah: u16 },
    #[error("invalid text for ayah {surah}:{ayah}")]
    InvalidText { surah: SurahId, ayah: u16 },
}

/// An edition whose integrity, coverage, and verse order have been checked.
#[derive(Debug)]
pub struct Reader {
    edition: Edition,
    kind: EditionKind,
    translator: Option<String>,
    coverage: RangeInclusive<SurahId>,
    manifest_sha256: String,
    surahs: Vec<Surah>,
}

impl Reader {
    /// Opens a local Arabic text edition.
    pub fn open(directory: impl AsRef<Path>) -> Result<Self, ReaderError> {
        Self::open_kind(directory.as_ref(), Some(EditionKind::ArabicText))
    }

    /// Opens a local translation. Pass a verse reference from the Arabic reader
    /// to this reader's `verse` method to read the corresponding translation.
    pub fn open_translation(directory: impl AsRef<Path>) -> Result<Self, ReaderError> {
        Self::open_kind(directory.as_ref(), Some(EditionKind::Translation))
    }

    /// Opens and validates a local package using the kind declared in its manifest.
    pub fn open_package(directory: impl AsRef<Path>) -> Result<Self, ReaderError> {
        Self::open_kind(directory.as_ref(), None)
    }

    fn open_kind(
        directory: &Path,
        expected_kind: Option<EditionKind>,
    ) -> Result<Self, ReaderError> {
        let manifest_path = directory.join("manifest.json");
        let manifest_json = read_file(&manifest_path)?;
        let header: ManifestHeader = decode(&manifest_json, &manifest_path)?;
        if !matches!(header.schema_version, 1 | 2) {
            return Err(ReaderError::UnsupportedSchema {
                version: header.schema_version,
            });
        }

        let manifest: Manifest = decode(&manifest_json, &manifest_path)?;
        let (kind, numbering) = manifest.validate(expected_kind)?;
        let first_surah = SurahId::try_from(manifest.first_surah)?;
        let last_surah = SurahId::try_from(manifest.last_surah)?;
        if first_surah > last_surah {
            return Err(ReaderError::InvalidMetadata { field: "coverage" });
        }

        let verses_path = directory.join("verses.json");
        let verses_json = read_file(&verses_path)?;
        if format!("{:x}", Sha256::digest(&verses_json)) != manifest.verses_sha256 {
            return Err(ReaderError::DigestMismatch { path: verses_path });
        }
        let verses = if header.schema_version == 2 {
            let payload: Document = decode(&verses_json, &verses_path)?;
            if payload.notice != manifest.attribution.notice {
                return Err(ReaderError::InvalidMetadata {
                    field: "payload.notice",
                });
            }
            payload.verses
        } else {
            let rows: Vec<VerseText> = decode(&verses_json, &verses_path)?;
            rows.into_iter()
                .map(|verse| VerseRow {
                    verse,
                    footnotes: None,
                })
                .collect()
        };
        let surahs = load_surahs(verses, kind, numbering, first_surah, last_surah)?;
        Ok(Self {
            kind,
            translator: manifest.translator,
            edition: Edition {
                provider: manifest.provider,
                id: manifest.id,
                revision: manifest.revision,
                language: manifest.language,
                numbering,
                attribution: manifest.attribution,
            },
            coverage: first_surah..=last_surah,
            manifest_sha256: format!("{:x}", Sha256::digest(&manifest_json)),
            surahs,
        })
    }

    pub fn edition(&self) -> &Edition {
        &self.edition
    }

    /// Returns the kind of text in the validated package.
    pub fn kind(&self) -> EditionKind {
        self.kind
    }

    /// Returns the inclusive range of complete surahs available in the edition.
    pub fn coverage(&self) -> RangeInclusive<SurahId> {
        self.coverage.clone()
    }

    /// Returns the lowercase SHA-256 digest of the validated manifest's exact bytes.
    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }

    /// The translator credited by a translation edition.
    pub fn translator(&self) -> Option<&str> {
        self.translator.as_deref()
    }

    pub fn surah(&self, id: SurahId) -> Result<&Surah, ReaderError> {
        id.number()
            .checked_sub(self.coverage.start().number())
            .and_then(|offset| self.surahs.get(usize::from(offset)))
            .ok_or(ReaderError::SurahUnavailable { surah: id })
    }

    pub fn verse(&self, reference: VerseRef) -> Result<&Verse, ReaderError> {
        if reference.numbering() != self.edition.numbering {
            return Err(ReaderError::NumberingMismatch);
        }
        let surah = self.surah(reference.surah())?;
        // Opening an edition checks that every verse in the declared surahs is present.
        Ok(&surah.verses[usize::from(reference.ayah() - 1)])
    }
}

#[derive(Deserialize)]
struct ManifestHeader {
    schema_version: u32,
}

#[derive(Deserialize)]
struct Manifest {
    provider: String,
    id: String,
    revision: String,
    kind: String,
    translator: Option<String>,
    language: String,
    numbering: String,
    first_surah: u16,
    last_surah: u16,
    verses_sha256: String,
    attribution: Attribution,
}

impl Manifest {
    fn validate(
        &self,
        expected_kind: Option<EditionKind>,
    ) -> Result<(EditionKind, VerseNumbering), ReaderError> {
        let numbering = match self.numbering.as_str() {
            "kufan" => VerseNumbering::Kufan,
            _ => {
                return Err(ReaderError::UnsupportedNumbering {
                    numbering: self.numbering.clone(),
                });
            }
        };
        for (field, value) in [
            ("provider", &self.provider),
            ("id", &self.id),
            ("revision", &self.revision),
            ("attribution.publisher", &self.attribution.publisher),
            ("attribution.source_url", &self.attribution.source_url),
            ("attribution.license_url", &self.attribution.license_url),
        ] {
            if !valid_text(value) {
                return Err(ReaderError::InvalidMetadata { field });
            }
        }
        let kind = match self.kind.as_str() {
            "arabic_text" => EditionKind::ArabicText,
            "translation" => EditionKind::Translation,
            _ => return Err(ReaderError::InvalidMetadata { field: "kind" }),
        };
        if expected_kind.is_some_and(|expected| expected != kind) {
            return Err(ReaderError::InvalidMetadata { field: "kind" });
        }
        if !valid_text(&self.language) || (kind == EditionKind::ArabicText && self.language != "ar")
        {
            return Err(ReaderError::InvalidMetadata { field: "language" });
        }
        if kind == EditionKind::Translation && !self.translator.as_deref().is_some_and(valid_text) {
            return Err(ReaderError::InvalidMetadata {
                field: "translator",
            });
        }
        let notice = &self.attribution.notice;
        if notice.trim().is_empty()
            || notice
                .chars()
                .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
        {
            return Err(ReaderError::InvalidMetadata {
                field: "attribution.notice",
            });
        }
        if self.verses_sha256.len() != 64
            || !self
                .verses_sha256
                .bytes()
                .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
        {
            return Err(ReaderError::InvalidMetadata {
                field: "verses_sha256",
            });
        }
        Ok((kind, numbering))
    }
}

#[derive(Deserialize)]
struct Document {
    notice: String,
    verses: Vec<VerseRow>,
}

#[derive(Deserialize)]
struct VerseRow {
    #[serde(flatten)]
    verse: VerseText,
    footnotes: Option<String>,
}

#[derive(Deserialize)]
struct VerseText {
    surah: u16,
    ayah: u16,
    text: String,
}

fn load_surahs(
    rows: Vec<VerseRow>,
    kind: EditionKind,
    numbering: VerseNumbering,
    first: SurahId,
    last: SurahId,
) -> Result<Vec<Surah>, ReaderError> {
    let mut surahs = Vec::new();
    let mut rows = rows.into_iter();
    for number in first.number()..=last.number() {
        let surah = SurahId::try_from(u16::from(number))?;
        let mut verses = Vec::new();
        for ayah in 1..=numbering.verse_count(surah) {
            let VerseRow {
                verse: row,
                footnotes,
            } = rows
                .next()
                .ok_or(ReaderError::MissingVerse { surah, ayah })?;
            if (row.surah, row.ayah) != (u16::from(number), ayah) {
                return Err(ReaderError::UnexpectedVerse {
                    surah,
                    ayah,
                    found_surah: row.surah,
                    found_ayah: row.ayah,
                });
            }
            if !valid_text(&row.text)
                || footnotes.as_ref().is_some_and(|notes| {
                    kind != EditionKind::Translation
                        || notes.chars().any(|ch| ch.is_control() && ch != '\n')
                })
            {
                return Err(ReaderError::InvalidText { surah, ayah });
            }
            verses.push(Verse {
                reference: VerseRef::new(numbering, surah, ayah)?,
                text: row.text,
                footnotes,
            });
        }
        surahs.push(Surah { verses });
    }
    if let Some(VerseRow { verse: row, .. }) = rows.next() {
        return Err(ReaderError::ExtraVerse {
            surah: row.surah,
            ayah: row.ayah,
        });
    }
    Ok(surahs)
}

fn valid_text(text: &str) -> bool {
    !text.trim().is_empty() && !text.chars().any(char::is_control)
}

fn read_file(path: &Path) -> Result<Vec<u8>, ReaderError> {
    let read = || {
        if !fs::metadata(path)?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular file",
            ));
        }
        fs::read(path)
    };
    read().map_err(|source| ReaderError::Open {
        path: path.to_owned(),
        source,
    })
}

fn decode<T: DeserializeOwned>(bytes: &[u8], path: &Path) -> Result<T, ReaderError> {
    serde_json::from_slice(bytes).map_err(|source| ReaderError::Json {
        path: path.to_owned(),
        source,
    })
}
