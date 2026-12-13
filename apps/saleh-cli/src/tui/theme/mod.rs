mod builtins;
mod caps;
mod icons;
mod loader;
mod tokens;

use std::path::Path;

use ratatui::style::{Modifier, Style};

pub(super) use builtins::Builtin;
pub(super) use caps::ColorLevel;
pub(super) use icons::{ASCII, Icons, UNICODE, ascii_by_default};
use tokens::{Swatch, Token};

pub(super) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Dark,
    Light,
    Terminal,
    Monochrome,
}

pub(super) struct Theme {
    name: String,
    kind: Kind,
    colors: [Swatch; Token::COUNT],
}

impl Default for Theme {
    fn default() -> Self {
        Builtin::Night.theme()
    }
}

impl Theme {
    pub(super) fn select(selection: Option<&Path>) -> (Self, Option<String>) {
        let Some(spec) = selection else {
            return (Self::default(), None);
        };
        if let Some(builtin) = spec.to_str().and_then(Builtin::find) {
            return (builtin.theme(), None);
        }
        match loader::load(spec) {
            Ok(theme) => (theme, None),
            Err(error) => {
                let fallback = Self::default();
                let warning = format!("{error}\nUsing {}.", fallback.name);
                (fallback, Some(warning))
            }
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn styles(&self, cap: ColorLevel) -> Styles {
        use Token::*;

        let cap = match self.kind {
            Kind::Dark | Kind::Light => cap,
            Kind::Terminal => cap.min(ColorLevel::Ansi16),
            Kind::Monochrome => ColorLevel::Monochrome,
        };
        let flat = cap <= ColorLevel::Ansi16;
        let color = |token: Token| self.colors[token as usize].color(cap);
        let paint = |foreground, background: Option<Token>| Style {
            fg: color(foreground),
            bg: if flat {
                None
            } else {
                background.and_then(color)
            },
            ..Style::new()
        };
        let emphasis = if flat { BOLD } else { Style::new() };
        Styles {
            flat,
            monochrome: cap == ColorLevel::Monochrome,
            base: paint(Fg, Some(Bg)),
            surface: paint(Fg, Some(Surface)),
            raised: paint(Fg, Some(Raised)),
            muted: paint(Muted, None),
            faint: paint(Faint, None),
            accent: paint(Accent, None).patch(emphasis),
            selected: if flat {
                Style::new().add_modifier(Modifier::REVERSED)
            } else {
                paint(SelFg, Some(Sel))
            },
            primary: if flat {
                paint(Accent, None).patch(BOLD)
            } else {
                paint(AccentFg, Some(Accent)).patch(BOLD)
            },
            ok: paint(Ok, None),
            warn: paint(Warn, None).patch(emphasis),
            error: paint(Err, None).patch(emphasis),
            arabic: paint(Arabic, None),
            arabic_dim: paint(ArabicDim, None),
            line: paint(Line, None),
            icons: &UNICODE,
        }
    }
}

pub(super) struct Styles {
    pub flat: bool,
    pub monochrome: bool,
    pub base: Style,
    pub surface: Style,
    pub raised: Style,
    pub muted: Style,
    pub faint: Style,
    pub accent: Style,
    pub selected: Style,
    pub primary: Style,
    pub ok: Style,
    pub warn: Style,
    pub error: Style,
    pub arabic: Style,
    pub arabic_dim: Style,
    pub line: Style,
    pub icons: &'static Icons,
}

#[cfg(test)]
mod tests {
    use ratatui::style::Color;

    use super::*;

    #[test]
    fn each_layered_builtin_has_its_own_background_accent_and_selection() {
        for (id, name, background, accent, selection) in [
            (
                "saleh-night",
                "Saleh Malam",
                (18, 22, 20),
                (216, 178, 90),
                (35, 68, 58),
            ),
            (
                "saleh-day",
                "Saleh Siang",
                (247, 245, 239),
                (138, 106, 18),
                (217, 230, 220),
            ),
            (
                "mushaf",
                "Mushaf",
                (243, 234, 211),
                (47, 107, 79),
                (207, 220, 196),
            ),
            (
                "high-contrast",
                "Kontras tinggi",
                (0, 0, 0),
                (255, 212, 0),
                (0, 229, 255),
            ),
        ] {
            let (theme, warning) = Theme::select(Some(Path::new(id)));
            assert!(warning.is_none());
            assert_eq!(theme.name, name);
            let styles = theme.styles(ColorLevel::TrueColor);
            let rgb = |(r, g, b)| Some(Color::Rgb(r, g, b));
            assert_eq!(styles.base.bg, rgb(background));
            assert_eq!(styles.accent.fg, rgb(accent));
            assert_eq!(styles.selected.bg, rgb(selection));
            assert!(!styles.flat);
        }
    }

    #[test]
    fn the_terminal_and_monochrome_builtins_limit_capable_terminals() {
        for (id, accent) in [("terminal", Some(Color::Yellow)), ("monochrome", None)] {
            let (theme, warning) = Theme::select(Some(Path::new(id)));
            assert!(warning.is_none());
            let styles = theme.styles(ColorLevel::TrueColor);
            assert!(styles.flat);
            assert_eq!(styles.accent.fg, accent);
            assert_eq!(styles.base.fg, None);
            assert_eq!(styles.surface.bg, None);
            assert_eq!(styles.raised.bg, None);
            assert!(styles.selected.add_modifier.contains(Modifier::REVERSED));
            assert!(styles.accent.add_modifier.contains(Modifier::BOLD));
        }
    }

    #[test]
    fn the_default_theme_downsamples_colors_and_removes_layers_on_flat_terminals() {
        let (theme, warning) = Theme::select(None);
        assert!(warning.is_none());
        assert_eq!(theme.name, "Saleh Malam");
        let indexed = theme.styles(ColorLevel::Ansi256);
        assert!(matches!(indexed.base.bg, Some(Color::Indexed(_))));
        assert_ne!(indexed.base.bg, indexed.surface.bg);
        assert_ne!(indexed.surface.bg, indexed.raised.bg);
        let terminal = theme.styles(ColorLevel::Ansi16);
        assert_eq!(terminal.accent.fg, Some(Color::Yellow));
        assert_eq!(terminal.selected.bg, None);
        assert_eq!(terminal.selected.add_modifier, Modifier::REVERSED);
        let monochrome = theme.styles(ColorLevel::Monochrome);
        assert_eq!(monochrome.accent.fg, None);
        assert_eq!(monochrome.selected.add_modifier, Modifier::REVERSED);
    }
}
