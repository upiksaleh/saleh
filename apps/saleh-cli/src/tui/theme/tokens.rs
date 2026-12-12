use ratatui::style::Color;

use super::ColorLevel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    Bg,
    Surface,
    Raised,
    Fg,
    Muted,
    Faint,
    Accent,
    AccentFg,
    Sel,
    SelFg,
    Ok,
    Warn,
    Err,
    Arabic,
    ArabicDim,
    Line,
}

impl Token {
    pub const COUNT: usize = Self::Line as usize + 1;

    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key.to_ascii_lowercase().as_str() {
            "bg" | "bg.app" | "app_bg" => Self::Bg,
            "surface" | "bg.panel" => Self::Surface,
            "raised" | "bg.card" => Self::Raised,
            "fg" | "text" | "text_primary" => Self::Fg,
            "muted" | "text.secondary" | "text_secondary" => Self::Muted,
            "faint" | "text.dim" | "text_dim" | "dim" => Self::Faint,
            "accent" => Self::Accent,
            "accentfg" | "accent.on" | "accent_on" => Self::AccentFg,
            "sel" | "sel.bg" => Self::Sel,
            "selfg" | "sel.fg" => Self::SelFg,
            "ok" => Self::Ok,
            "warn" => Self::Warn,
            "err" | "danger" => Self::Err,
            "arabic" | "quran.arabic" => Self::Arabic,
            "arabicdim" => Self::ArabicDim,
            "line" | "border" => Self::Line,
            _ => return None,
        })
    }

    fn terminal_color(self) -> Option<Color> {
        match self {
            Self::Accent | Self::Warn => Some(Color::Yellow),
            Self::Ok => Some(Color::Green),
            Self::Err => Some(Color::Red),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Swatch {
    pub rgb: u32,
    pub ansi256: u8,
    pub ansi16: Option<Color>,
}

impl Swatch {
    pub fn new(rgb: u32, ansi16: Option<Color>) -> Self {
        Self {
            rgb,
            ansi256: nearest_256(rgb),
            ansi16,
        }
    }

    pub fn color(self, cap: ColorLevel) -> Option<Color> {
        match cap {
            ColorLevel::TrueColor => Some(Color::Rgb(
                (self.rgb >> 16) as u8,
                (self.rgb >> 8) as u8,
                self.rgb as u8,
            )),
            ColorLevel::Ansi256 => Some(Color::Indexed(self.ansi256)),
            ColorLevel::Ansi16 => self.ansi16,
            ColorLevel::Monochrome => None,
        }
    }
}

pub(super) fn palette(colors: [(Token, u32); Token::COUNT]) -> [Swatch; Token::COUNT] {
    let mut result = [Swatch::new(0, None); Token::COUNT];
    for (token, rgb) in colors {
        result[token as usize] = Swatch::new(rgb, token.terminal_color());
    }
    result
}

// The standardized part of the xterm palette has a color cube and a grayscale ramp.
fn nearest_256(rgb: u32) -> u8 {
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    let distance = |red, green, blue| {
        r.abs_diff(red).pow(2) + g.abs_diff(green).pow(2) + b.abs_diff(blue).pow(2)
    };
    let levels = [0, 95, 135, 175, 215, 255];
    let mut best = (u32::MAX, 16);
    for (ri, &red) in levels.iter().enumerate() {
        for (gi, &green) in levels.iter().enumerate() {
            for (bi, &blue) in levels.iter().enumerate() {
                best = best.min((distance(red, green, blue), 16 + ri * 36 + gi * 6 + bi));
            }
        }
    }
    for index in 0..24 {
        let value = 8 + index as u32 * 10;
        best = best.min((distance(value, value, value), 232 + index));
    }
    best.1 as u8
}
