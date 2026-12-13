use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use toml_edit::{Document, Item};

use crate::profile::{create_directory, sync_directory};

use super::messages::Language;
use super::queue::{Repeat, parse_speed};
use super::sections::quran::TextMode;
use super::theme::Builtin;

const FILE: &str = "settings.toml";

/// Interface choices kept in the profile; a missing value uses the built-in default.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Preferences {
    pub theme: Option<Builtin>,
    pub ascii_icons: Option<bool>,
    pub language: Option<Language>,
    pub navigator: Option<bool>,
    pub text_mode: Option<TextMode>,
    pub speed: Option<f64>,
    pub repeat: Option<Repeat>,
}

/// Where the preferences live and whether Saleh may rewrite them.
pub(super) struct PreferenceFile {
    path: PathBuf,
    /// Set when the file could not be read, so a save does not replace the user's text.
    problem: Option<String>,
}

impl PreferenceFile {
    pub fn load(profile: &Path) -> (Self, Preferences) {
        let path = profile.join(FILE);
        let result = match fs::read_to_string(&path) {
            Ok(source) => parse(&source),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(preferences) => (
                Self {
                    path,
                    problem: None,
                },
                preferences,
            ),
            Err(error) => {
                let problem = format!("{}: {}", path.display(), error.trim_end());
                (
                    Self {
                        path,
                        problem: Some(problem),
                    },
                    Preferences::default(),
                )
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Replaces the file atomically; a file that failed to load is left untouched.
    pub fn save(&self, preferences: &Preferences) -> Result<(), String> {
        if let Some(problem) = &self.problem {
            return Err(problem.clone());
        }
        self.write(&render(preferences))
            .map_err(|error| format!("{}: {error}", self.path.display()))
    }

    fn write(&self, text: &str) -> io::Result<()> {
        let directory = self.path.parent().unwrap_or(Path::new("."));
        create_directory(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error| error.error)?;
        sync_directory(directory)
    }
}

fn parse(source: &str) -> Result<Preferences, String> {
    let document = Document::parse(source).map_err(|error| error.to_string())?;
    let mut preferences = Preferences::default();
    for (key, item) in document.iter() {
        match key {
            "theme" => {
                let name = text(key, item)?;
                preferences.theme =
                    Some(Builtin::find(name).ok_or_else(|| format!("unknown theme {name:?}"))?);
            }
            "ascii_icons" => preferences.ascii_icons = Some(flag(key, item)?),
            "navigator" => preferences.navigator = Some(flag(key, item)?),
            "language" => {
                preferences.language = Some(match text(key, item)? {
                    "en" => Language::En,
                    "id" => Language::Id,
                    other => return Err(format!("unknown language {other:?}")),
                });
            }
            "text_view" => {
                let name = text(key, item)?;
                preferences.text_mode = Some(
                    TextMode::from_id(name).ok_or_else(|| format!("unknown text view {name:?}"))?,
                );
            }
            "speed" => {
                let value = item
                    .as_float()
                    .map(|speed| speed.to_string())
                    .or_else(|| item.as_integer().map(|speed| speed.to_string()))
                    .ok_or_else(|| format!("{key:?} must be a number"))?;
                preferences.speed =
                    Some(parse_speed(&value).ok_or_else(|| format!("unknown speed {value}"))?);
            }
            "repeat" => {
                let name = text(key, item)?;
                preferences.repeat =
                    Some(Repeat::parse(name).ok_or_else(|| format!("unknown repeat {name:?}"))?);
            }
            // Keys from newer versions are kept readable by older ones.
            _ => (),
        }
    }
    Ok(preferences)
}

fn text<'a>(key: &str, item: &'a Item) -> Result<&'a str, String> {
    item.as_str()
        .ok_or_else(|| format!("{key:?} must be a string"))
}

fn flag(key: &str, item: &Item) -> Result<bool, String> {
    item.as_bool()
        .ok_or_else(|| format!("{key:?} must be true or false"))
}

fn render(preferences: &Preferences) -> String {
    let mut text = String::from("# Saleh rewrites this file when a setting changes.\n");
    if let Some(theme) = preferences.theme {
        text.push_str(&format!("theme = \"{}\"\n", theme.id()));
    }
    if let Some(language) = preferences.language {
        text.push_str(&format!("language = \"{}\"\n", language.code()));
    }
    if let Some(mode) = preferences.text_mode {
        text.push_str(&format!("text_view = \"{}\"\n", mode.id()));
    }
    if let Some(navigator) = preferences.navigator {
        text.push_str(&format!("navigator = {navigator}\n"));
    }
    if let Some(ascii) = preferences.ascii_icons {
        text.push_str(&format!("ascii_icons = {ascii}\n"));
    }
    if let Some(speed) = preferences.speed {
        text.push_str(&format!("speed = {speed:?}\n"));
    }
    if let Some(repeat) = preferences.repeat {
        text.push_str(&format!("repeat = \"{}\"\n", repeat.name()));
    }
    text
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn saves_and_reloads_every_preference() {
        let temp = tempdir().unwrap();
        let (file, loaded) = PreferenceFile::load(temp.path());
        assert_eq!(loaded, Preferences::default());
        let preferences = Preferences {
            theme: Some(Builtin::find("mushaf").unwrap()),
            ascii_icons: Some(true),
            language: Some(Language::Id),
            navigator: Some(false),
            text_mode: Some(TextMode::Translation),
            speed: Some(1.25),
            repeat: Some(Repeat::Surah),
        };
        file.save(&preferences).unwrap();
        let (file, loaded) = PreferenceFile::load(temp.path());
        assert!(file.problem().is_none());
        assert_eq!(loaded, preferences);
    }

    #[test]
    fn keeps_a_broken_file_and_reports_where_it_failed() {
        let temp = tempdir().unwrap();
        let path = temp.path().join(FILE);
        for source in [
            "theme = 3",
            "theme = \"neon\"",
            "language = \"fr\"",
            "theme = ",
        ] {
            fs::write(&path, source).unwrap();
            let (file, loaded) = PreferenceFile::load(temp.path());
            assert_eq!(loaded, Preferences::default());
            let problem = file.problem().unwrap();
            assert!(problem.contains(FILE), "{problem}");
            assert!(file.save(&Preferences::default()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), source);
        }
        fs::write(&path, "future_option = 1\nnavigator = false\n").unwrap();
        let (_, loaded) = PreferenceFile::load(temp.path());
        assert_eq!(loaded.navigator, Some(false));
    }
}
