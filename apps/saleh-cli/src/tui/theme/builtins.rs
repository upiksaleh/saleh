use super::{Kind, Theme, Token, tokens::palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) enum Builtin {
    Night,
    Day,
    Mushaf,
    HighContrast,
    Terminal,
    Monochrome,
}

impl Builtin {
    pub const ALL: [Self; 6] = [
        Self::Night,
        Self::Day,
        Self::Mushaf,
        Self::HighContrast,
        Self::Terminal,
        Self::Monochrome,
    ];

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| {
            let (id, label, _) = item.metadata();
            name.eq_ignore_ascii_case(id) || name.eq_ignore_ascii_case(label)
        })
    }

    pub fn name(self) -> &'static str {
        self.metadata().1
    }

    pub fn id(self) -> &'static str {
        self.metadata().0
    }

    fn metadata(self) -> (&'static str, &'static str, Kind) {
        match self {
            Self::Night => ("saleh-night", "Saleh Malam", Kind::Dark),
            Self::Day => ("saleh-day", "Saleh Siang", Kind::Light),
            Self::Mushaf => ("mushaf", "Mushaf", Kind::Light),
            Self::HighContrast => ("high-contrast", "Kontras tinggi", Kind::Dark),
            Self::Terminal => ("terminal", "Terminal 16 warna", Kind::Terminal),
            Self::Monochrome => ("monochrome", "Monokrom", Kind::Monochrome),
        }
    }

    pub(in crate::tui) fn theme(self) -> Theme {
        let (_, name, kind) = self.metadata();
        let colors = match self {
            Self::Night | Self::Terminal | Self::Monochrome => NIGHT,
            Self::Day => DAY,
            Self::Mushaf => MUSHAF,
            Self::HighContrast => HIGH_CONTRAST,
        };
        Theme {
            name: name.into(),
            kind,
            colors: palette(colors),
        }
    }
}

use Token::*;

const NIGHT: [(Token, u32); Token::COUNT] = [
    (Bg, 0x121614),
    (Surface, 0x1d2923),
    (Raised, 0x26372d),
    (Fg, 0xebe6d5),
    (Muted, 0xbbc5b5),
    (Faint, 0x97ab9a),
    (Accent, 0xd8b25a),
    (AccentFg, 0x121614),
    (Sel, 0x23443a),
    (SelFg, 0xebe6d5),
    (Ok, 0x8bd5a3),
    (Warn, 0xefc67a),
    (Err, 0xff9b91),
    (Arabic, 0xf0e4c7),
    (ArabicDim, 0xb8aa8b),
    (Line, 0x557160),
];

const DAY: [(Token, u32); Token::COUNT] = [
    (Bg, 0xf7f5ef),
    (Surface, 0xeaece4),
    (Raised, 0xe1e5db),
    (Fg, 0x28352e),
    (Muted, 0x4b5a50),
    (Faint, 0x566751),
    (Accent, 0x8a6a12),
    (AccentFg, 0xfff9e7),
    (Sel, 0xd9e6dc),
    (SelFg, 0x21352b),
    (Ok, 0x27693e),
    (Warn, 0x805800),
    (Err, 0x9e322c),
    (Arabic, 0x173e30),
    (ArabicDim, 0x4a6052),
    (Line, 0x778575),
];

const MUSHAF: [(Token, u32); Token::COUNT] = [
    (Bg, 0xf3ead3),
    (Surface, 0xeae0c7),
    (Raised, 0xddd0b4),
    (Fg, 0x302b21),
    (Muted, 0x5e5644),
    (Faint, 0x6a604b),
    (Accent, 0x2f6b4f),
    (AccentFg, 0xf6efdd),
    (Sel, 0xcfdcc4),
    (SelFg, 0x294133),
    (Ok, 0x255f3e),
    (Warn, 0x7a541b),
    (Err, 0x91392f),
    (Arabic, 0x2c4935),
    (ArabicDim, 0x546048),
    (Line, 0x8c856e),
];

const HIGH_CONTRAST: [(Token, u32); Token::COUNT] = [
    (Bg, 0x000000),
    (Surface, 0x171717),
    (Raised, 0x272727),
    (Fg, 0xffffff),
    (Muted, 0xf0f0f0),
    (Faint, 0xcecece),
    (Accent, 0xffd400),
    (AccentFg, 0x000000),
    (Sel, 0x00e5ff),
    (SelFg, 0x000000),
    (Ok, 0x69ff8f),
    (Warn, 0xffe27a),
    (Err, 0xff8080),
    (Arabic, 0xffffff),
    (ArabicDim, 0xd0d0d0),
    (Line, 0xaaaaaa),
];
