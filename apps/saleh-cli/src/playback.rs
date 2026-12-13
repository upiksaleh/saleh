use std::{path::Path, process::Command, time::Duration};

use super::audio_library::PlaybackRecord;
use super::profile::{StoreResult, data_directory};
use saleh_reader::SurahId;

const INSTALL: &str =
    "Install mpv and make it available on PATH (Ubuntu: apt install mpv; macOS: brew install mpv).";

pub(crate) fn doctor() -> StoreResult<Vec<u8>> {
    let profile = data_directory()?;
    let status = match Command::new("mpv")
        .args(["--no-config", "--version"])
        .output()
    {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("available")
            .to_owned(),
        _ => format!("unavailable. {INSTALL}"),
    };
    let platform = if cfg!(unix) {
        ""
    } else {
        "Local playback requires Unix.\n"
    };
    Ok(format!("Profile: {}\nmpv: {status}\n{platform}", profile.display()).into_bytes())
}

#[derive(Debug)]
pub(crate) struct BackendUnavailable(std::io::Error);

impl std::fmt::Display for BackendUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot start mpv: {}. {INSTALL}", self.0)
    }
}

impl std::error::Error for BackendUnavailable {}

pub(crate) struct Playback {
    #[cfg(unix)]
    session: saleh_player::Session,
    #[cfg(unix)]
    progress: Option<Progress>,
    pub reciter: String,
    pub source: String,
    pub attribution: String,
    pub surah: SurahId,
    pub streaming: bool,
    pub resumable: bool,
    pub position: Duration,
    pub paused: bool,
}

/// An HTTPS stream from a catalog entry that is not resolved by a provider.
#[derive(Clone)]
pub(crate) struct StreamTrack {
    pub url: ureq::http::Uri,
    pub surah: SurahId,
    pub reciter: String,
    pub source: String,
    pub attribution: String,
    /// Where to save the listening position; only for files with a SHA-256.
    pub record: Option<PlaybackRecord>,
}

pub(crate) fn stream_track(
    track: StreamTrack,
    output: Option<&str>,
    from_start: bool,
) -> StoreResult<()> {
    eprintln!("Opening catalog stream: {}", track.url);
    if track.record.is_none() {
        eprintln!("Stream revision unavailable. Your listening position is not saved.");
    }
    Playback::stream_track(&data_directory()?, track, from_start, output)?.control()
}

#[cfg(unix)]
pub(crate) use saleh_player::SeekInfo;

#[cfg(not(unix))]
#[derive(Clone, Copy, Default)]
pub(crate) struct SeekInfo {
    pub seekable: bool,
    pub duration: Option<Duration>,
}

pub(crate) fn play(
    surah: SurahId,
    output: Option<&str>,
    installation: Option<i64>,
    from_start: bool,
) -> StoreResult<()> {
    Playback::local(&data_directory()?, surah, installation, from_start, output)?.control()
}

pub(crate) fn stream(
    record: saleh_recitation::Recording,
    output: Option<&str>,
    from_start: bool,
) -> StoreResult<()> {
    eprintln!("Opening MP3Quran stream: {}", record.url);
    if record.sha256.is_none() {
        eprintln!(
            "Stream revision unavailable. Download this recording to save your listening position."
        );
    }
    Playback::stream(&data_directory()?, record, from_start, output)?.control()
}

#[cfg(not(unix))]
impl Playback {
    pub fn local(
        _: &Path,
        _: SurahId,
        _: Option<i64>,
        _: bool,
        _: Option<&str>,
    ) -> StoreResult<Self> {
        Err("local playback requires Unix".into())
    }
    pub fn stream(
        _: &Path,
        _: saleh_recitation::Recording,
        _: bool,
        _: Option<&str>,
    ) -> StoreResult<Self> {
        Err("stream playback requires Unix".into())
    }
    pub fn local_revision(
        _: &Path,
        _: SurahId,
        _: Option<i64>,
        _: &str,
        _: bool,
    ) -> StoreResult<Self> {
        Err("local playback requires Unix".into())
    }
    pub fn stream_track(_: &Path, _: StreamTrack, _: bool, _: Option<&str>) -> StoreResult<Self> {
        Err("stream playback requires Unix".into())
    }
    pub fn resume_local(_: &Path, _: &PlaybackRecord) -> StoreResult<Option<Self>> {
        Err("local playback requires Unix".into())
    }
    fn control(self) -> StoreResult<()> {
        unreachable!()
    }
    pub fn checkpoint(&mut self) -> StoreResult<()> {
        unreachable!()
    }
    pub fn poll(&mut self) -> StoreResult<bool> {
        unreachable!()
    }
    pub fn pause(&mut self, _: bool) -> StoreResult<()> {
        unreachable!()
    }
    pub fn seek_info(&mut self) -> StoreResult<SeekInfo> {
        unreachable!()
    }
    pub fn seek(&mut self, _: Duration) -> StoreResult<bool> {
        unreachable!()
    }
    pub fn set_speed(&mut self, _: f64) -> StoreResult<()> {
        unreachable!()
    }
    pub fn set_loop(&mut self, _: bool) -> StoreResult<()> {
        unreachable!()
    }
}

#[cfg(unix)]
use local::Progress;

#[cfg(unix)]
mod local {
    use super::*;
    use crate::audio_library::{AudioLibrary, Manifest, RevisionChanged};
    use saleh_player::{AudioFormat, PlayerError, Session};
    use std::fs::File;
    use std::io::{self, BufRead, Write};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    };

    pub(super) struct Progress {
        library: AudioLibrary,
        record: PlaybackRecord,
    }

    impl Progress {
        fn start(&self, from_start: bool) -> StoreResult<Duration> {
            let ms = if from_start {
                0
            } else {
                self.library.position(
                    &self.record.provider,
                    &self.record.item,
                    self.record.surah.number(),
                    &self.record.digest,
                )?
            };
            Ok(Duration::from_millis(ms))
        }
        fn save(&mut self, position: Duration) -> StoreResult<()> {
            self.library
                .save(&self.record, position.as_millis().try_into()?)
        }
    }

    fn player_error(error: PlayerError) -> Box<dyn std::error::Error> {
        match error {
            PlayerError::Start(cause) => BackendUnavailable(cause).into(),
            _ => error.into(),
        }
    }

    impl Playback {
        pub fn local(
            profile: &Path,
            surah: SurahId,
            installation: Option<i64>,
            from_start: bool,
            output: Option<&str>,
        ) -> StoreResult<Self> {
            Self::open_local(profile, surah, installation, from_start, output, None)
        }

        pub fn local_revision(
            profile: &Path,
            surah: SurahId,
            installation: Option<i64>,
            digest: &str,
            from_start: bool,
        ) -> StoreResult<Self> {
            Self::open_local(profile, surah, installation, from_start, None, Some(digest))
        }

        pub fn resume_local(profile: &Path, saved: &PlaybackRecord) -> StoreResult<Option<Self>> {
            let library = AudioLibrary::open(profile)?;
            let Some((record, file)) = library.resume_recording(saved)? else {
                return Ok(None);
            };
            Self::play_local(library, record, file, saved.surah, false, None).map(Some)
        }

        fn open_local(
            profile: &Path,
            surah: SurahId,
            installation: Option<i64>,
            from_start: bool,
            output: Option<&str>,
            expected_digest: Option<&str>,
        ) -> StoreResult<Self> {
            let library = AudioLibrary::open(profile)?;
            let (record, file) = library.recording(surah, installation)?;
            if expected_digest.is_some_and(|digest| digest != record.sha256) {
                return Err(RevisionChanged.into());
            }
            Self::play_local(library, record, file, surah, from_start, output)
        }

        fn play_local(
            library: AudioLibrary,
            record: Manifest,
            file: File,
            surah: SurahId,
            from_start: bool,
            output: Option<&str>,
        ) -> StoreResult<Self> {
            let source = format!("{}/{}", record.provider, record.id);
            let progress = Progress {
                library,
                record: PlaybackRecord {
                    provider: record.provider,
                    item: record.id,
                    surah,
                    digest: record.sha256,
                    reciter: record.reciter.clone(),
                    streaming: false,
                },
            };
            let position = progress.start(from_start)?;
            let format = if record.format == "wav" {
                AudioFormat::Wav
            } else {
                AudioFormat::Mp3
            };
            let session =
                Session::play_from(file, format, output, position).map_err(player_error)?;
            Ok(Self {
                session,
                progress: Some(progress),
                reciter: record.reciter,
                surah,
                source,
                attribution: record.attribution,
                streaming: false,
                resumable: true,
                position,
                paused: false,
            })
        }

        pub fn stream(
            profile: &Path,
            record: saleh_recitation::Recording,
            from_start: bool,
            output: Option<&str>,
        ) -> StoreResult<Self> {
            let set = record.recitation;
            let source = format!("mp3quran/{}/{}", set.code, record.surah);
            let progress = if let Some(digest) = record.sha256 {
                Some(Progress {
                    library: AudioLibrary::open(profile)?,
                    record: PlaybackRecord {
                        provider: "mp3quran".into(),
                        item: set.code,
                        surah: record.surah,
                        digest,
                        reciter: set.reciter.name.clone(),
                        streaming: true,
                    },
                })
            } else {
                None
            };
            let position = progress
                .as_ref()
                .map(|p| p.start(from_start))
                .transpose()?
                .unwrap_or_default();
            let session =
                Session::stream_from(&record.url, output, position).map_err(player_error)?;
            let attribution = format!("{} · {} · MP3Quran", set.style, set.riwayahs.join(", "));
            Ok(Self {
                session,
                resumable: progress.is_some(),
                progress,
                reciter: set.reciter.name,
                source,
                attribution,
                surah: record.surah,
                streaming: true,
                position,
                paused: false,
            })
        }

        pub fn stream_track(
            profile: &Path,
            track: StreamTrack,
            from_start: bool,
            output: Option<&str>,
        ) -> StoreResult<Self> {
            let progress = match track.record {
                Some(record) => Some(Progress {
                    library: AudioLibrary::open(profile)?,
                    record,
                }),
                None => None,
            };
            let position = progress
                .as_ref()
                .map(|p| p.start(from_start))
                .transpose()?
                .unwrap_or_default();
            let session =
                Session::stream_from(&track.url, output, position).map_err(player_error)?;
            Ok(Self {
                session,
                resumable: progress.is_some(),
                progress,
                reciter: track.reciter,
                source: track.source,
                attribution: track.attribution,
                surah: track.surah,
                streaming: true,
                position,
                paused: false,
            })
        }

        fn save(&mut self) -> StoreResult<()> {
            if let Some(progress) = &mut self.progress {
                progress.save(self.position)?;
            }
            Ok(())
        }

        fn finished(&mut self) -> StoreResult<bool> {
            if self.session.finished()? {
                self.position = Duration::ZERO;
                self.save()?;
                return Ok(true);
            }
            Ok(false)
        }

        pub fn poll(&mut self) -> StoreResult<bool> {
            if self.finished()? {
                return Ok(true);
            }
            match self.session.position() {
                Ok(position) => self.position = position,
                Err(_) if self.finished()? => return Ok(true),
                Err(error) => return Err(error.into()),
            }
            Ok(false)
        }

        pub fn checkpoint(&mut self) -> StoreResult<()> {
            if self.progress.is_some() && !self.poll()? {
                self.save()?;
            }
            Ok(())
        }

        pub fn pause(&mut self, paused: bool) -> StoreResult<()> {
            self.session.set_paused(paused)?;
            self.paused = paused;
            if paused {
                self.checkpoint()?;
            }
            Ok(())
        }

        pub fn seek_info(&mut self) -> StoreResult<SeekInfo> {
            Ok(self.session.seek_info()?)
        }

        pub fn set_speed(&mut self, speed: f64) -> StoreResult<()> {
            Ok(self.session.set_speed(speed)?)
        }

        pub fn set_loop(&mut self, repeat: bool) -> StoreResult<()> {
            Ok(self.session.set_loop(repeat)?)
        }

        pub fn seek(&mut self, offset: Duration) -> StoreResult<bool> {
            self.session.seek(offset)?;
            let finished = self.poll()?;
            if !finished {
                self.save()?;
            }
            Ok(finished)
        }

        pub(super) fn control(mut self) -> StoreResult<()> {
            let interrupted = Arc::new(AtomicBool::new(false));
            for sig in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
                signal_hook::flag::register(sig, Arc::clone(&interrupted))?;
            }
            let mut out = io::stdout().lock();
            writeln!(
                out,
                "Playing surah {} — {} ({})\n{}",
                self.surah, self.reciter, self.source, self.attribution
            )?;
            let offset = self.position.as_millis();
            if offset != 0 {
                writeln!(out, "Resumed at {offset} ms")?;
            }
            writeln!(out, "Commands: pause, resume, seek MS, position, quit")?;
            out.flush()?;
            let (sender, input) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                for line in io::stdin().lock().lines() {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
            let mut closed = false;
            let poll = Duration::from_millis(150);
            loop {
                if self.finished()? {
                    return Ok(());
                }
                if interrupted.load(Ordering::Relaxed) {
                    break;
                }
                if closed {
                    std::thread::sleep(poll);
                    continue;
                }
                let line = match input.recv_timeout(poll) {
                    Ok(line) => line?,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) if self.paused => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        closed = true;
                        continue;
                    }
                };
                let words: Vec<_> = line.split_whitespace().collect();
                match words.as_slice() {
                    ["quit"] => break,
                    ["pause"] | ["resume"] => {
                        self.pause(words[0] == "pause")?;
                        writeln!(out, "{}", if self.paused { "Paused" } else { "Playing" })?;
                    }
                    ["seek", ms] => {
                        let Ok(offset) = ms.parse() else {
                            eprintln!("Enter seek followed by a position in milliseconds.");
                            continue;
                        };
                        if self.seek(Duration::from_millis(offset))? {
                            continue;
                        }
                        writeln!(out, "Position: {} ms", self.position.as_millis())?;
                    }
                    ["position"] => {
                        writeln!(out, "Position: {} ms", self.session.position()?.as_millis())?
                    }
                    [] => continue,
                    _ => {
                        eprintln!(
                            "Unknown command. Enter pause, resume, seek MS, position, or quit."
                        );
                    }
                }
                out.flush()?;
            }
            self.checkpoint()
        }
    }
}
