use std::ffi::OsString;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::tui) enum ColorLevel {
    Monochrome,
    Ansi16,
    Ansi256,
    TrueColor,
}

impl ColorLevel {
    pub(in crate::tui) fn detect(mut env: impl FnMut(&str) -> Option<OsString>) -> Self {
        if env("NO_COLOR").is_some_and(|value| !value.is_empty()) {
            return Self::Monochrome;
        }
        let colorterm = env("COLORTERM");
        let term = env("TERM");
        let contains = |value: &Option<OsString>, part| {
            value
                .as_ref()
                .is_some_and(|value| value.to_string_lossy().to_ascii_lowercase().contains(part))
        };
        if contains(&colorterm, "truecolor") || contains(&colorterm, "24bit") {
            Self::TrueColor
        } else if contains(&term, "256color") {
            Self::Ansi256
        } else {
            Self::Ansi16
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_terminal_colors_with_no_color_taking_precedence() {
        for (colorterm, term, no_color, level) in [
            ("truecolor", "xterm-256color", None, ColorLevel::TrueColor),
            ("24BIT", "xterm", None, ColorLevel::TrueColor),
            ("", "screen-256color", None, ColorLevel::Ansi256),
            ("", "xterm", None, ColorLevel::Ansi16),
            ("", "", None, ColorLevel::Ansi16),
            (
                "truecolor",
                "xterm-256color",
                Some("1"),
                ColorLevel::Monochrome,
            ),
            ("", "xterm-256color", Some(""), ColorLevel::Ansi256),
        ] {
            let detected = ColorLevel::detect(|key| {
                match key {
                    "COLORTERM" => Some(colorterm),
                    "TERM" => Some(term),
                    "NO_COLOR" => no_color,
                    _ => None,
                }
                .map(OsString::from)
            });
            assert_eq!(detected, level);
        }
    }
}
