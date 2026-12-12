use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::style::Color;
use toml_edit::{Document, Item, TableLike};

use super::{Builtin, Kind, Swatch, Theme, Token};

pub(super) fn load(path: &Path) -> Result<Theme, String> {
    let mut path = path.to_owned();
    let mut seen = HashSet::from([path.clone()]);
    let mut chain = Vec::new();
    let mut theme = loop {
        let file = ThemeFile::read(path)?;
        let parent = file.meta("extends")?;
        let Some((name, item)) = parent else {
            chain.push(file);
            break Theme::default();
        };
        let name = name.trim();
        if let Some(builtin) = Builtin::find(name) {
            chain.push(file);
            break builtin.theme();
        }
        if Path::new(name).file_name().is_none_or(|stem| stem != name) {
            return Err(file.error(item, "meta.extends must be a theme name or filename"));
        }
        let mut filename = name.to_owned();
        if !filename.ends_with(".toml") {
            filename.push_str(".toml");
        }
        path = file.path.with_file_name(filename);
        if !seen.insert(path.clone()) {
            return Err(file.error(item, "theme inheritance contains a cycle"));
        }
        if !path.exists() {
            return Err(file.error(item, &format!("unknown parent theme {name:?}")));
        }
        chain.push(file);
    };
    for file in chain.iter().rev() {
        file.apply(&mut theme)?;
    }
    Ok(theme)
}

struct ThemeFile {
    path: PathBuf,
    document: Document<String>,
}

impl ThemeFile {
    fn read(path: PathBuf) -> Result<Self, String> {
        let source =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let document = Document::parse(source)
            .map_err(|error| format!("{}: {}", path.display(), error.to_string().trim_end()))?;
        Ok(Self { path, document })
    }

    fn table(&self, key: &str) -> Result<Option<&dyn TableLike>, String> {
        self.document
            .get(key)
            .map(|item| {
                item.as_table_like()
                    .ok_or_else(|| self.error(item, &format!("{key} must be a table")))
            })
            .transpose()
    }

    fn meta(&self, key: &str) -> Result<Option<(&str, &Item)>, String> {
        self.table("meta")?
            .and_then(|table| table.get(key))
            .map(|item| {
                item.as_str()
                    .map(|text| (text, item))
                    .ok_or_else(|| self.error(item, &format!("meta.{key} must be a string")))
            })
            .transpose()
    }

    fn apply(&self, theme: &mut Theme) -> Result<(), String> {
        theme.name = self.meta("name")?.map_or_else(
            || {
                self.path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |(name, _)| name.to_owned(),
        );
        if let Some((kind, item)) = self.meta("kind")? {
            theme.kind = match kind.trim().to_ascii_lowercase().as_str() {
                "dark" | "gelap" => Kind::Dark,
                "light" | "terang" => Kind::Light,
                "terminal" => Kind::Terminal,
                "monochrome" => Kind::Monochrome,
                _ => return Err(self.error(item, "unknown meta.kind")),
            };
        }
        if let Some(colors) = self.table("colors")? {
            self.apply_colors(theme, "", colors)?;
        }
        Ok(())
    }

    fn apply_colors(
        &self,
        theme: &mut Theme,
        prefix: &str,
        table: &dyn TableLike,
    ) -> Result<(), String> {
        for (name, item) in table.iter() {
            let key = format!("{prefix}{name}");
            let options = item.as_table_like();
            if let Some(nested) = options.filter(|options| {
                !["rgb", "hex", "ansi256", "ansi16"]
                    .iter()
                    .any(|field| options.contains_key(field))
            }) {
                self.apply_colors(theme, &format!("{key}."), nested)?;
            } else if let Some(token) = Token::from_key(&key) {
                let swatch = &mut theme.colors[token as usize];
                *swatch = self.swatch(item, options, swatch.ansi16)?;
            }
        }
        Ok(())
    }

    fn swatch(
        &self,
        item: &Item,
        options: Option<&dyn TableLike>,
        ansi16: Option<Color>,
    ) -> Result<Swatch, String> {
        let rgb = match options {
            Some(table) => table.get("rgb").or_else(|| table.get("hex")),
            None => Some(item),
        };
        let message = "expected an RGB value such as \"#224466\"";
        let rgb = rgb.ok_or_else(|| self.error(item, message))?;
        let rgb = rgb
            .as_str()
            .and_then(parse_rgb)
            .ok_or_else(|| self.error(rgb, message))?;
        let mut swatch = Swatch::new(rgb, ansi16);
        if let Some(index) = options.and_then(|table| table.get("ansi256")) {
            swatch.ansi256 = index
                .as_integer()
                .and_then(|index| u8::try_from(index).ok())
                .ok_or_else(|| self.error(index, "ansi256 must be an integer from 0 to 255"))?;
        }
        if let Some(ansi) = options.and_then(|table| table.get("ansi16")) {
            swatch.ansi16 = ansi
                .as_str()
                .and_then(parse_ansi16)
                .ok_or_else(|| self.error(ansi, "ansi16 must be a terminal color name"))?;
        }
        Ok(swatch)
    }

    fn error(&self, item: &Item, message: &str) -> String {
        let line = item.span().map_or(1, |span| {
            self.document.raw().as_bytes()[..span.start]
                .split(|&byte| byte == b'\n')
                .count()
        });
        format!("{}:{line}: {message}", self.path.display())
    }
}

fn parse_rgb(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 6) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    if hex.len() == 3 {
        let (r, g, b) = (value >> 8, (value >> 4) & 15, value & 15);
        Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
    } else {
        Some(value)
    }
}

fn parse_ansi16(text: &str) -> Option<Option<Color>> {
    if matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "none" | "default" | "-" | "reset"
    ) {
        return Some(None);
    }
    let color = text.parse::<Color>().ok()?;
    (!matches!(color, Color::Rgb(_, _, _) | Color::Indexed(_))).then_some(Some(color))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::theme::ColorLevel;

    #[test]
    fn loads_quranify_names_and_keeps_explicit_color_fallbacks() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("import.toml");
        fs::write(
            &path,
            r##"
[meta]
name = "Imported theme"
kind = "dark"

[colors]
"bg.app" = { rgb = "#102132", ansi256 = 233, ansi16 = "none" }
bg.panel = { rgb = "#203142", ansi256 = 235 }
text = { rgb = "#fdecdb", ansi256 = 223, ansi16 = "reset" }
accent = { rgb = "#537", ansi256 = 141, ansi16 = "magenta" }
"accent.on" = { rgb = "#ffffff", ansi256 = 231 }
"bar.badge.stream.bg" = { rgb = "#396480", ansi256 = 66 }
"##,
        )
        .unwrap();
        let theme = load(&path).unwrap();
        assert_eq!(theme.name, "Imported theme");
        let styles = theme.styles(ColorLevel::TrueColor);
        assert_eq!(styles.base.bg, Some(Color::Rgb(16, 33, 50)));
        assert_eq!(styles.surface.bg, Some(Color::Rgb(32, 49, 66)));
        assert_eq!(styles.accent.fg, Some(Color::Rgb(85, 51, 119)));
        assert_eq!(styles.primary.fg, Some(Color::Rgb(255, 255, 255)));
        assert_eq!(
            theme.styles(ColorLevel::Ansi256).accent.fg,
            Some(Color::Indexed(141))
        );
        assert_eq!(
            theme.styles(ColorLevel::Ansi16).accent.fg,
            Some(Color::Magenta)
        );
    }

    #[test]
    fn inherits_missing_tokens_through_a_local_file_and_a_builtin() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("parent.toml");
        let child = temp.path().join("child.toml");
        fs::write(
            &parent,
            "[meta]\nextends = 'mushaf'\n[colors]\nfg = '#235'\n",
        )
        .unwrap();
        fs::write(
            &child,
            "[meta]\nextends = 'parent'\n[colors]\naccent = '#005fff'\n",
        )
        .unwrap();
        let theme = load(&child).unwrap();
        assert_eq!(theme.name, "child");
        assert_eq!(theme.kind, Kind::Light);
        let styles = theme.styles(ColorLevel::TrueColor);
        assert_eq!(styles.base.bg, Some(Color::Rgb(243, 234, 211)));
        assert_eq!(styles.base.fg, Some(Color::Rgb(34, 51, 85)));
        assert_eq!(styles.accent.fg, Some(Color::Rgb(0, 95, 255)));
        assert_eq!(
            theme.styles(ColorLevel::Ansi256).accent.fg,
            Some(Color::Indexed(27))
        );
    }

    #[test]
    fn uses_the_default_and_reports_the_file_and_line_of_invalid_theme_data() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("broken.toml");
        for (source, line, message) in [
            (
                "[colors]\naccent = { rgb = '#000', ansi256 = 256 }\n",
                2,
                "ansi256",
            ),
            ("[meta]\nkind = 'unknown'\n", 2, "meta.kind"),
            ("[meta]\nextends = 'broken'\n", 2, "cycle"),
            ("[meta]\nextends = 'missing'\n", 2, "unknown parent theme"),
        ] {
            fs::write(&path, source).unwrap();
            let (theme, warning) = Theme::select(Some(&path));
            assert_eq!(theme.name, "Saleh Malam");
            let warning = warning.unwrap();
            assert!(
                warning.contains(&format!("{}:{line}:", path.display())),
                "{warning}"
            );
            assert!(warning.contains(message), "{warning}");
            assert_eq!(fs::read_to_string(&path).unwrap(), source);
        }

        let source = "[colors]\naccent = @\n";
        fs::write(&path, source).unwrap();
        let (theme, warning) = Theme::select(Some(&path));
        assert_eq!(theme.name, "Saleh Malam");
        let warning = warning.unwrap();
        assert!(warning.contains(path.to_str().unwrap()), "{warning}");
        assert!(warning.contains("line 2"), "{warning}");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
    }
}
