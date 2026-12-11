use std::process::Command;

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

#[cfg(not(unix))]
pub(crate) fn play(_: SurahId, _: Option<&str>, _: Option<i64>, _: bool) -> StoreResult<()> {
    Err("local playback requires Unix".into())
}

#[cfg(unix)]
pub(crate) use local::{play, stream};

#[cfg(not(unix))]
pub(crate) fn stream(_: saleh_recitation::Recording, _: Option<&str>, _: bool) -> StoreResult<()> {
    Err("stream playback requires Unix".into())
}

#[cfg(unix)]
mod local {
    use super::{INSTALL, StoreResult, SurahId, data_directory};
    use std::io::{self, BufRead, Write};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    };
    use std::time::Duration;

    use crate::audio_library::AudioLibrary;
    use saleh_player::{AudioFormat, PlayerError, Session};

    struct Progress<'a> {
        library: &'a AudioLibrary,
        provider: &'a str,
        item: &'a str,
        surah: u8,
        digest: &'a str,
    }

    impl Progress<'_> {
        fn start(&self, from_start: bool) -> StoreResult<u64> {
            if from_start {
                return Ok(0);
            }
            self.library
                .position(self.provider, self.item, self.surah, self.digest)
        }

        fn save(&self, position: Duration) -> StoreResult<()> {
            self.library.save(
                self.provider,
                self.item,
                self.surah,
                self.digest,
                position.as_millis().try_into()?,
            )
        }
    }

    pub(crate) fn play(
        surah: SurahId,
        output: Option<&str>,
        installation: Option<i64>,
        from_start: bool,
    ) -> StoreResult<()> {
        let library = AudioLibrary::open(&data_directory()?)?;
        let (record, file) = library.recording(surah, installation)?;
        let progress = Progress {
            library: &library,
            provider: &record.provider,
            item: &record.id,
            surah: record.surah,
            digest: &record.sha256,
        };
        let offset = progress.start(from_start)?;
        let format = if record.format == "wav" {
            AudioFormat::Wav
        } else {
            AudioFormat::Mp3
        };
        control(
            Session::play_from(file, format, output, Duration::from_millis(offset)),
            format!(
                "Playing surah {surah} — {} ({}/{})\n{}",
                record.reciter, record.provider, record.id, record.attribution
            ),
            Some(progress),
            offset,
        )
    }

    pub(crate) fn stream(
        record: saleh_recitation::Recording,
        output: Option<&str>,
        from_start: bool,
    ) -> StoreResult<()> {
        let set = record.recitation;
        let library;
        let mut progress = None;
        let mut offset = 0;
        if let Some(sha) = &record.sha256 {
            library = AudioLibrary::open(&data_directory()?)?;
            let p = Progress {
                library: &library,
                provider: "mp3quran",
                item: &set.code,
                surah: record.surah.number(),
                digest: sha,
            };
            offset = p.start(from_start)?;
            progress = Some(p);
        } else {
            eprintln!(
                "Stream revision unavailable. Download this recording to save your listening position."
            );
        }
        eprintln!("Opening MP3Quran stream: {}", record.url);
        control(
            Session::stream_from(&record.url, output, Duration::from_millis(offset)),
            format!(
                "Playing surah {} — {} (mp3quran/{}/{})\n{} · {} · MP3Quran",
                record.surah,
                set.reciter.name,
                set.code,
                record.surah,
                set.style,
                set.riwayahs.join(", ")
            ),
            progress,
            offset,
        )
    }

    fn checkpoint(session: &mut Session, progress: &Option<Progress<'_>>) -> StoreResult<()> {
        if let Some(p) = progress {
            match session.position() {
                Ok(position) => p.save(position)?,
                Err(_) if session.finished()? => p.save(Duration::ZERO)?,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn control(
        session: Result<Session, PlayerError>,
        credit: String,
        progress: Option<Progress<'_>>,
        offset: u64,
    ) -> StoreResult<()> {
        let mut session = session.map_err(|e| match e {
            PlayerError::Start(_) => format!("{e}. {INSTALL}"),
            _ => e.to_string(),
        })?;
        let interrupted = Arc::new(AtomicBool::new(false));
        for sig in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
            signal_hook::flag::register(sig, Arc::clone(&interrupted))?;
        }
        let mut out = io::stdout().lock();
        writeln!(out, "{credit}")?;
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
        let mut paused = false;
        let mut closed = false;
        let poll = Duration::from_millis(150);
        loop {
            if session.finished()? {
                if let Some(p) = &progress {
                    p.save(Duration::ZERO)?;
                }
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
                Err(RecvTimeoutError::Disconnected) if paused => break,
                Err(RecvTimeoutError::Disconnected) => {
                    closed = true;
                    continue;
                }
            };
            let words: Vec<_> = line.split_whitespace().collect();
            match words.as_slice() {
                ["quit"] => break,
                ["pause"] | ["resume"] => {
                    paused = words[0] == "pause";
                    session.set_paused(paused)?;
                    if paused {
                        checkpoint(&mut session, &progress)?;
                    }
                    writeln!(out, "{}", if paused { "Paused" } else { "Playing" })?;
                }
                ["seek", ms] => {
                    let Ok(offset) = ms.parse() else {
                        eprintln!("Enter seek followed by a position in milliseconds.");
                        continue;
                    };
                    session.seek(Duration::from_millis(offset))?;
                    if session.finished()? {
                        continue;
                    }
                    let position = session.position()?;
                    if let Some(p) = &progress {
                        p.save(position)?;
                    }
                    writeln!(out, "Position: {} ms", position.as_millis())?;
                }
                ["position"] => writeln!(out, "Position: {} ms", session.position()?.as_millis())?,
                [] => continue,
                _ => {
                    eprintln!("Unknown command. Enter pause, resume, seek MS, position, or quit.");
                }
            }
            out.flush()?;
        }
        checkpoint(&mut session, &progress)
    }
}
