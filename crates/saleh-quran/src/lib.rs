//! Quran addresses and verse numbering.

use std::error::Error;
use std::fmt;

/// A Quran chapter number between 1 and 114.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SurahId(u8);

impl SurahId {
    pub fn number(self) -> u8 {
        self.0
    }
}

impl TryFrom<u16> for SurahId {
    type Error = ReferenceError;

    fn try_from(number: u16) -> Result<Self, Self::Error> {
        if (1..=114).contains(&number) {
            Ok(Self(number as u8))
        } else {
            Err(ReferenceError::InvalidSurah { number })
        }
    }
}

impl fmt::Display for SurahId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The verse divisions used in an edition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerseNumbering {
    Kufan,
}

impl VerseNumbering {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Kufan => "kufan",
        }
    }

    pub fn verse_count(self, surah: SurahId) -> u16 {
        match self {
            Self::Kufan => KUFAN_VERSE_COUNTS[usize::from(surah.number() - 1)],
        }
    }
}

/// A verse address validated against its numbering system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VerseRef {
    numbering: VerseNumbering,
    surah: SurahId,
    ayah: u16,
}

impl VerseRef {
    pub fn new(
        numbering: VerseNumbering,
        surah: SurahId,
        ayah: u16,
    ) -> Result<Self, ReferenceError> {
        let last_ayah = numbering.verse_count(surah);
        if !(1..=last_ayah).contains(&ayah) {
            return Err(ReferenceError::InvalidAyah {
                surah,
                ayah,
                last_ayah,
            });
        }
        Ok(Self {
            numbering,
            surah,
            ayah,
        })
    }

    pub fn numbering(self) -> VerseNumbering {
        self.numbering
    }

    pub fn surah(self) -> SurahId {
        self.surah
    }

    pub fn ayah(self) -> u16 {
        self.ayah
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceError {
    InvalidSurah {
        number: u16,
    },
    InvalidAyah {
        surah: SurahId,
        ayah: u16,
        last_ayah: u16,
    },
}

impl fmt::Display for ReferenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSurah { number } => {
                write!(formatter, "surah {number} is out of range (1–114)")
            }
            Self::InvalidAyah {
                surah,
                ayah,
                last_ayah,
            } => write!(
                formatter,
                "ayah {surah}:{ayah} is out of range (1–{last_ayah})"
            ),
        }
    }
}

impl Error for ReferenceError {}

// Surah ayah counts from Tanzil Quran Metadata v1.0, https://tanzil.net/docs/Quran_Metadata.
const KUFAN_VERSE_COUNTS: [u16; 114] = [
    7, 286, 200, 176, 120, 165, 206, 75, 129, 109, 123, 111, 43, 52, 99, 128, 111, 110, 98, 135,
    112, 78, 118, 64, 77, 227, 93, 88, 69, 60, 34, 30, 73, 54, 45, 83, 182, 88, 75, 85, 54, 53, 89,
    59, 37, 35, 38, 29, 18, 45, 60, 49, 62, 55, 78, 96, 29, 22, 24, 13, 14, 11, 11, 18, 12, 12, 30,
    52, 52, 44, 28, 28, 20, 56, 40, 31, 50, 40, 46, 42, 29, 19, 36, 25, 22, 17, 19, 26, 30, 20, 15,
    21, 11, 8, 8, 19, 5, 8, 8, 11, 11, 8, 3, 9, 5, 4, 7, 3, 6, 3, 5, 4, 5, 6,
];
