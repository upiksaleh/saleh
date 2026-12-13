//! Control playback of a local file or HTTPS stream through mpv JSON IPC on Unix.
#![cfg(unix)]

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::{net::UnixStream, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("cannot start mpv: {0}")]
    Start(io::Error),
    #[error("mpv IPC: {0}")]
    Io(#[from] io::Error),
    #[error("invalid mpv response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("mpv: {0}")]
    Backend(String),
}

type Result<T> = std::result::Result<T, PlayerError>;
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
pub enum AudioFormat {
    Wav,
    Mp3,
}

/// The current media's seek capability and duration as reported by mpv.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeekInfo {
    pub seekable: bool,
    pub duration: Option<Duration>,
}

pub struct Session {
    child: Child,
    ipc: BufReader<UnixStream>,
    request_id: u64,
    loaded: bool,
    restarted: bool,
    ended: bool,
}

impl Session {
    /// Play an open regular file positioned at its beginning.
    pub fn play(file: File, format: AudioFormat, output: Option<&str>) -> Result<Self> {
        Self::play_from(file, format, output, Duration::ZERO)
    }

    /// Resume a verified local revision after the media is ready.
    pub fn play_from(
        file: File,
        format: AudioFormat,
        output: Option<&str>,
        offset: Duration,
    ) -> Result<Self> {
        Self::start(Stdio::from(file), "fd://0", format, output, offset)
    }

    /// Open a caller-selected HTTPS MP3 stream.
    pub fn stream(url: &http::Uri, output: Option<&str>) -> Result<Self> {
        Self::stream_from(url, output, Duration::ZERO)
    }

    pub fn stream_from(url: &http::Uri, output: Option<&str>, offset: Duration) -> Result<Self> {
        if url.scheme_str() != Some("https") || url.authority().is_none() {
            return Err(PlayerError::Backend(
                "expected an absolute HTTPS stream URL".into(),
            ));
        }
        Self::start(
            Stdio::null(),
            &url.to_string(),
            AudioFormat::Mp3,
            output,
            offset,
        )
    }

    fn start(
        input: Stdio,
        media: &str,
        format: AudioFormat,
        output: Option<&str>,
        offset: Duration,
    ) -> Result<Self> {
        let (socket, peer) = UnixStream::pair()?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        let demuxer = match format {
            AudioFormat::Wav => "wav",
            AudioFormat::Mp3 => "mp3",
        };
        // Local playback uses fd 0 for the checked asset. With terminal output disabled, fd 1
        // carries only IPC. mpv exits when the controlling socket closes.
        let mut command = Command::new("mpv");
        command
            .args([
                "--no-config",
                "--load-scripts=no",
                "--ytdl=no",
                "--tls-verify=yes",
                "--cache-on-disk=no",
                "--no-terminal",
                "--idle=yes",
                "--no-video",
                "--audio-display=no",
                "--autoload-files=no",
                "--access-references=no",
                "--resume-playback=no",
                "--save-position-on-quit=no",
                "--demuxer=lavf",
                "--input-ipc-client=fd://1",
            ])
            .arg(format!("--demuxer-lavf-format={demuxer}"));
        if let Some(output) = output {
            command.arg(format!("--ao={output}"));
        }
        if !offset.is_zero() {
            command.arg("--pause");
        }
        let child = command
            .process_group(0)
            .stdin(input)
            .stdout(OwnedFd::from(peer))
            .stderr(Stdio::null())
            .spawn()
            .map_err(PlayerError::Start)?;
        let mut session = Self {
            child,
            ipc: BufReader::new(socket),
            request_id: 0,
            loaded: false,
            restarted: false,
            ended: false,
        };
        session.request(json!(["loadfile", media, "replace"]))?;
        let deadline = Instant::now() + Duration::from_secs(30);
        while !(session.ended || session.loaded && session.restarted) {
            session.message(deadline)?;
        }
        if !offset.is_zero() {
            session.seek(offset)?;
            session.set_paused(false)?;
        }
        Ok(session)
    }

    fn message(&mut self, deadline: Instant) -> Result<Value> {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        self.ipc.get_ref().set_read_timeout(Some(remaining))?;
        let mut line = String::new();
        if self.ipc.read_line(&mut line)? == 0 {
            return Err(PlayerError::Backend("IPC closed unexpectedly".into()));
        }
        let value: Value = serde_json::from_str(&line)?;
        match value["event"].as_str() {
            Some("file-loaded") => self.loaded = true,
            Some("seek") => self.restarted = false,
            Some("playback-restart") => self.restarted = true,
            Some("end-file") if value["reason"] == "eof" => self.ended = true,
            Some("end-file") => {
                return Err(PlayerError::Backend(format!(
                    "playback ended: {}",
                    value["file_error"]
                        .as_str()
                        .or(value["reason"].as_str())
                        .unwrap_or("unknown error")
                )));
            }
            _ => {}
        }
        Ok(value)
    }

    fn reply(&mut self, command: &Value) -> Result<Value> {
        self.request_id += 1;
        let packet = json!({"command": command, "request_id": self.request_id});
        writeln!(self.ipc.get_mut(), "{packet}")?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let reply = self.message(deadline)?;
            if reply["request_id"].as_u64() == Some(self.request_id) {
                return Ok(reply);
            }
        }
    }

    fn request(&mut self, command: Value) -> Result<Value> {
        let reply = self.reply(&command)?;
        Self::response(&command, reply)
    }

    fn response(command: &Value, mut reply: Value) -> Result<Value> {
        match reply["error"].as_str() {
            Some("success") => Ok(reply["data"].take()),
            error => Err(PlayerError::Backend(format!(
                "{}: {}",
                command[0],
                error.unwrap_or("missing result")
            ))),
        }
    }

    fn optional_property(&mut self, name: &str) -> Result<Value> {
        let command = json!(["get_property", name]);
        let reply = self.reply(&command)?;
        match reply["error"].as_str() {
            Some("property unavailable" | "property not found") => Ok(Value::Null),
            _ => Self::response(&command, reply),
        }
    }

    /// Query seek support without assuming that a stream exposes a duration.
    pub fn seek_info(&mut self) -> Result<SeekInfo> {
        let seekable = self
            .optional_property("seekable")?
            .as_bool()
            .unwrap_or(false);
        let duration = self
            .optional_property("duration")?
            .as_f64()
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .filter(|duration| !duration.is_zero());
        Ok(SeekInfo { seekable, duration })
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<()> {
        self.request(json!(["set_property", "pause", paused]))?;
        Ok(())
    }

    /// Set the playback speed; mpv keeps the pitch.
    pub fn set_speed(&mut self, speed: f64) -> Result<()> {
        self.request(json!(["set_property", "speed", speed]))?;
        Ok(())
    }

    /// Play the current file again from the start each time it ends.
    pub fn set_loop(&mut self, repeat: bool) -> Result<()> {
        let value = if repeat { "inf" } else { "no" };
        self.request(json!(["set_property", "loop-file", value]))?;
        Ok(())
    }

    pub fn seek(&mut self, position: Duration) -> Result<()> {
        self.restarted = false;
        self.request(json!(["seek", position.as_secs_f64(), "absolute+exact"]))?;
        let deadline = Instant::now() + TIMEOUT;
        while !self.restarted && !self.ended {
            self.message(deadline)?;
        }
        Ok(())
    }

    pub fn position(&mut self) -> Result<Duration> {
        let seconds = self.request(json!(["get_property", "time-pos"]))?;
        seconds
            .as_f64()
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .ok_or_else(|| PlayerError::Backend("invalid time-pos".into()))
    }

    pub fn finished(&mut self) -> Result<bool> {
        // A reply also drains pending end-file events from the socket.
        if !self.ended {
            self.request(json!(["get_property", "idle-active"]))?;
        }
        Ok(self.ended)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.ipc.get_mut().write_all(b"{\"command\":[\"quit\"]}\n");
        let deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
