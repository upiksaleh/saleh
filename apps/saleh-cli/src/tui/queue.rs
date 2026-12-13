//! Tracks that can be played again later: the play queue, repeat and speed.

use std::path::Path;

use saleh_reader::SurahId;

use crate::audio_library::{PlaybackRecord, RevisionChanged};
use crate::playback::{Playback, StreamTrack};
use crate::profile::StoreResult;
use crate::tui::messages::Language;
use crate::tui::surahs;
use crate::{catalog, catalogs};

/// A recording that the player can open again, from the start or from its saved position.
#[derive(Clone)]
pub(in crate::tui) struct Track {
    pub surah: SurahId,
    pub reciter: String,
    pub source: Source,
}

#[derive(Clone)]
pub(in crate::tui) enum Source {
    /// A recording in the profile.
    Local {
        installation: Option<i64>,
        digest: String,
    },
    /// An MP3Quran stream, resolved again each time it opens.
    Mp3Quran(String),
    /// A media file listed in a catalog, with the hosts its redirects may reach.
    Media {
        track: StreamTrack,
        hosts: Vec<String>,
    },
    /// The last listening position.
    Saved(PlaybackRecord),
}

impl Track {
    pub fn label(&self) -> String {
        format!("{} · {}", surahs::name(self.surah), self.reciter)
    }

    pub fn streaming(&self) -> bool {
        match &self.source {
            Source::Local { .. } => false,
            Source::Saved(record) => record.streaming,
            Source::Mp3Quran(_) | Source::Media { .. } => true,
        }
    }

    /// Whether both name the same recording of the same surah.
    pub fn same(&self, other: &Self) -> bool {
        self.surah == other.surah && self.key() == other.key()
    }

    fn key(&self) -> String {
        match &self.source {
            Source::Local { digest, .. } => digest.clone(),
            Source::Saved(record) => record.digest.clone(),
            Source::Mp3Quran(code) => format!("mp3quran:{code}"),
            Source::Media { track, .. } => track.url.to_string(),
        }
    }

    /// Open the track; this may use the network, so it runs off the interface thread.
    pub fn open(
        &self,
        profile: &Path,
        offline: bool,
        language: Language,
        from_start: bool,
    ) -> StoreResult<Playback> {
        match &self.source {
            Source::Local {
                installation,
                digest,
            } => Playback::local_revision(profile, self.surah, *installation, digest, from_start),
            Source::Mp3Quran(code) => {
                let record = catalog::online(offline, language)?.resolve(code, self.surah)?;
                Playback::stream(profile, record, from_start, None)
            }
            Source::Media { track, hosts } => {
                if offline {
                    return Err("this catalog recording needs a network connection".into());
                }
                let track = catalogs::play::follow_redirects(track.clone(), hosts)?;
                Playback::stream_track(profile, track, from_start, None)
            }
            Source::Saved(saved) => {
                if let Some(player) = Playback::resume_local(profile, saved)? {
                    return Ok(player);
                }
                if !saved.streaming || offline {
                    return Err("the saved recording is not available".into());
                }
                let recording =
                    catalog::online(offline, language)?.resolve(&saved.item, saved.surah)?;
                if recording.sha256.as_deref() != Some(&saved.digest) {
                    return Err(RevisionChanged.into());
                }
                Playback::stream(profile, recording, false, None)
            }
        }
    }
}

/// What happens when a recording ends.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::tui) enum Repeat {
    #[default]
    Off,
    Surah,
}

impl Repeat {
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "repeat-off",
            Self::Surah => "repeat-surah",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Surah => "surah",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Self::Off),
            "surah" => Some(Self::Surah),
            _ => None,
        }
    }

    /// Repeating one ayah needs ayah timings, which no recording has yet.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Surah,
            Self::Surah => Self::Off,
        }
    }
}

/// Playback speeds, slowest first.
pub(in crate::tui) const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// The next speed up or down, or `None` at the end of the range.
pub(in crate::tui) fn step_speed(speed: f64, faster: bool) -> Option<f64> {
    if faster {
        SPEEDS.iter().copied().find(|s| *s > speed + 1e-9)
    } else {
        SPEEDS.iter().rev().copied().find(|s| *s < speed - 1e-9)
    }
}

/// A speed from the settings file, kept only when it is one of the steps.
pub(in crate::tui) fn parse_speed(text: &str) -> Option<f64> {
    let speed: f64 = text.parse().ok()?;
    SPEEDS
        .iter()
        .copied()
        .find(|step| (step - speed).abs() < 1e-9)
}

/// `1.0×`, `0.75×`, `1.25×`.
pub(in crate::tui) fn speed_label(speed: f64, times: &str) -> String {
    let text = format!("{speed:.2}");
    let text = text.strip_suffix('0').unwrap_or(&text);
    format!("{text}{times}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_steps_stop_at_both_ends() {
        assert_eq!(step_speed(1.0, true), Some(1.25));
        assert_eq!(step_speed(1.0, false), Some(0.75));
        assert_eq!(step_speed(2.0, true), None);
        assert_eq!(step_speed(0.5, false), None);
        assert_eq!(parse_speed("1.5"), Some(1.5));
        assert_eq!(parse_speed("1.3"), None);
        assert_eq!(speed_label(1.0, "×"), "1.0×");
        assert_eq!(speed_label(0.75, "×"), "0.75×");
        assert_eq!(speed_label(2.0, "x"), "2.0x");
    }

    #[test]
    fn repeat_cycles_between_off_and_surah() {
        assert_eq!(Repeat::Off.next(), Repeat::Surah);
        assert_eq!(Repeat::Surah.next(), Repeat::Off);
        assert_eq!(Repeat::parse(Repeat::Surah.name()), Some(Repeat::Surah));
    }
}
