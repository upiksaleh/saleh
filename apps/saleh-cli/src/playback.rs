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
pub(crate) fn play(_: SurahId, _: Option<&str>) -> StoreResult<()> {
    Err("local playback requires Unix".into())
}

#[cfg(unix)]
pub(crate) use local::{play, stream};

#[cfg(not(unix))]
pub(crate) fn stream(_: saleh_recitation::Recording, _: Option<&str>) -> StoreResult<()> {
    Err("stream playback requires Unix".into())
}

#[cfg(unix)]
mod local {
    use super::{INSTALL, StoreResult, SurahId, data_directory};
    use std::fs::{self, File};
    use std::io::{self, BufRead, Seek, Write};
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Duration;

    use saleh_player::{AudioFormat, PlayerError, Session};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};

    #[derive(Deserialize)]
    struct Recording {
        schema_version: u32,
        surah: u8,
        provider: String,
        id: String,
        reciter: String,
        attribution: String,
        format: String,
        sha256: String,
    }

    impl Recording {
        fn open(surah: SurahId) -> StoreResult<(Self, File, AudioFormat)> {
            let dir = data_directory()?.join("recordings").join(surah.to_string());
            let manifest = dir.join("manifest.json");
            let bytes = fs::read(&manifest).map_err(|e| {
                format!(
                    "Cannot open {}: {e}. Install the local recording for surah {surah} here.",
                    manifest.display()
                )
            })?;
            let record: Self = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Invalid {}: {e}", manifest.display()))?;
            if record.schema_version != 1
                || record.surah != surah.number()
                || [
                    &record.provider,
                    &record.id,
                    &record.reciter,
                    &record.attribution,
                ]
                .iter()
                .any(|s| s.trim().is_empty())
            {
                return Err(format!("Invalid recording metadata in {}", manifest.display()).into());
            }
            let format = match record.format.as_str() {
                "wav" => AudioFormat::Wav,
                "mp3" => AudioFormat::Mp3,
                _ => return Err("recording format must be wav or mp3".into()),
            };
            let path = dir.join(format!("audio.{}", record.format));
            if !path.is_file() {
                return Err(format!("Recording file missing: {}", path.display()).into());
            }
            let mut file = File::open(&path)?;
            let mut digest = Sha256::new();
            io::copy(&mut file, &mut digest)?;
            if format!("{:x}", digest.finalize()) != record.sha256 {
                return Err(format!(
                    "Recording digest mismatch: {}. Restore the original file.",
                    path.display()
                )
                .into());
            }
            file.rewind()?;
            Ok((record, file, format))
        }
    }

    pub(crate) fn play(surah: SurahId, output: Option<&str>) -> StoreResult<()> {
        let (record, file, format) = Recording::open(surah)?;
        let session = Session::play(file, format, output);
        control(
            session,
            format!(
                "Playing surah {surah} — {} ({}/{})\n{}",
                record.reciter, record.provider, record.id, record.attribution
            ),
        )
    }

    pub(crate) fn stream(
        record: saleh_recitation::Recording,
        output: Option<&str>,
    ) -> StoreResult<()> {
        let set = record.recitation;
        eprintln!("Opening MP3Quran stream: {}", record.url);
        let session = Session::stream(&record.url, output);
        control(
            session,
            format!(
                "Playing surah {} — {} (mp3quran/{}/{})\n{} · {} · MP3Quran",
                record.surah,
                set.reciter.name,
                set.code,
                record.surah,
                set.style,
                set.riwayahs.join(", ")
            ),
        )
    }

    fn control(session: Result<Session, PlayerError>, credit: String) -> StoreResult<()> {
        let mut session = session.map_err(|e| match e {
            PlayerError::Start(_) => format!("{e}. {INSTALL}"),
            _ => e.to_string(),
        })?;
        let mut out = io::stdout().lock();
        writeln!(out, "{credit}")?;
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
        while !session.finished()? {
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
                    writeln!(out, "{}", if paused { "Paused" } else { "Playing" })?;
                }
                ["seek", ms] => {
                    let Ok(offset) = ms.parse() else {
                        eprintln!("Enter seek followed by a position in milliseconds.");
                        continue;
                    };
                    session.seek(Duration::from_millis(offset))?;
                    if session.finished()? {
                        break;
                    }
                    writeln!(out, "Position: {} ms", session.position()?.as_millis())?;
                }
                ["position"] => writeln!(out, "Position: {} ms", session.position()?.as_millis())?,
                [] => continue,
                _ => {
                    eprintln!("Unknown command. Enter pause, resume, seek MS, position, or quit.");
                }
            }
            out.flush()?;
        }
        Ok(())
    }
}
