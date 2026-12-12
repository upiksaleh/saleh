use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::time::Duration;

use fs4::FileExt;
use saleh_recitation::{Mp3Quran, Recording, SurahId, media_uri};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::{
    Agent, Body,
    http::{HeaderMap, Response},
};

use crate::audio_library::{AudioLibrary, Manifest, digest};
use crate::profile::{StoreResult, create_directory, data_directory, sync_directory};

#[derive(Deserialize, Serialize)]
struct Partial {
    url: String,
    etag: Option<String>,
    total: Option<u64>,
    sha256: Option<String>,
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> StoreResult<Option<&'a str>> {
    Ok(headers.get(name).map(|h| h.to_str()).transpose()?)
}

fn strong_etag(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with('"')
        && value.ends_with('"')
        && value[1..value.len() - 1]
            .bytes()
            .all(|b| b == b'!' || (b'#'..=b'~').contains(&b))
}

pub(crate) fn run(api: Mp3Quran, code: &str, surah: SurahId) -> StoreResult<Vec<u8>> {
    let mut first = true;
    let (id, sha) = download(
        &data_directory()?,
        api,
        code,
        surah,
        &mut |received, total| {
            if first {
                eprintln!(
                    "Downloading {code} from byte {received} ({} bytes total)",
                    total
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "unknown".into())
                );
                first = false;
            } else {
                eprintln!("Received {received} bytes");
            }
        },
    )?;
    Ok(format!(
        "Available offline: installation {id}, MP3Quran {code}, surah {surah}\nSHA-256: {sha}\n"
    )
    .into_bytes())
}

pub(crate) fn download(
    profile: &Path,
    api: Mp3Quran,
    code: &str,
    surah: SurahId,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> StoreResult<(i64, String)> {
    let mut library = AudioLibrary::open(profile)?;
    let staging = library.root.join("transfers").join(surah.to_string());
    create_directory(&staging)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(staging.join("download.lock"))?;
    FileExt::lock(&lock)?;
    let record = api.resolve(code, surah)?;
    let dir = staging.join(format!("{:x}", Sha256::digest(code.as_bytes())));
    create_directory(&dir)?;
    let agent = Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)));
    #[cfg(all(test, unix))]
    let agent = if crate::fixture_tests::enabled() {
        agent.middleware(crate::fixture_tests::replay)
    } else {
        agent
    };
    install(&mut library, &dir, &agent.build().into(), &record, progress)
}

fn read_partial(path: &Path) -> StoreResult<Option<Partial>> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

// Only send a validator back to the exact resource which issued it.
fn response(
    agent: &Agent,
    record: &Recording,
    saved: Option<&Partial>,
    offset: u64,
) -> StoreResult<(String, Response<Body>, bool)> {
    let mut url = record.url.to_string();
    for _ in 0..6 {
        let mut req = agent.get(&url).header("Accept-Encoding", "identity");
        let partial = saved.filter(|p| {
            p.url == url
                && p.sha256 == record.sha256
                && offset > 0
                && p.total.is_none_or(|n| offset < n)
                && (record.sha256.is_some() || p.etag.as_deref().is_some_and(strong_etag))
        });
        if let Some(partial) = partial {
            req = req.header("Range", format!("bytes={offset}-"));
            if let Some(tag) = partial.etag.as_deref().filter(|e| strong_etag(e)) {
                req = req.header("If-Range", tag);
            }
        }
        let resp = req.call()?;
        match resp.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                let location =
                    header(resp.headers(), "location")?.ok_or("Missing media redirect location")?;
                // MP3Quran returns absolute CDN links. Also accept origin-relative links.
                let destination = if location.starts_with('/') && !location.starts_with("//") {
                    let origin = media_uri(&url)?;
                    format!("https://{}{location}", origin.authority().unwrap())
                } else {
                    location.to_owned()
                };
                url = media_uri(&destination)?.to_string();
            }
            _ => return Ok((url, resp, partial.is_some())),
        }
    }
    Err("Too many MP3Quran media redirects".into())
}

fn range_total(range: &str, offset: u64) -> Option<u64> {
    let (interval, total) = range.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = interval.split_once('-')?;
    let total: u64 = total.parse().ok()?;
    let first: u64 = first.parse().ok()?;
    let last: u64 = last.parse().ok()?;
    (first == offset && first <= last && last.checked_add(1) == Some(total)).then_some(total)
}

fn validate_response(
    resp: &Response<Body>,
    record: &Recording,
    saved: Option<&Partial>,
    meta: &Path,
    offset: u64,
    ranged: bool,
) -> StoreResult<(Option<String>, Option<u64>)> {
    let status = resp.status().as_u16();
    if status != 200 && !(ranged && status == 206) {
        return Err(format!("Audio download returned HTTP {status}").into());
    }

    let h = resp.headers();
    if header(h, "content-encoding")?.is_some_and(|s| s != "identity") {
        return Err("Unexpected audio content encoding".into());
    }
    let etag = header(h, "etag")?
        .filter(|v| strong_etag(v))
        .map(str::to_owned);
    let length: Option<u64> = header(h, "content-length")?.map(str::parse).transpose()?;
    let total = if status == 206 {
        let total = header(h, "content-range")?.and_then(|r| range_total(r, offset));
        let valid = total.is_some_and(|n| {
            length.is_none_or(|len| len == n - offset)
                && saved.is_some_and(|p| {
                    (p.etag.is_none() || p.etag == etag) && p.total.is_none_or(|v| v == n)
                })
        });
        if !valid {
            fs::remove_file(meta)?;
            return Err(
                "Invalid Content-Range or changed ETag. Repeat the download to restart.".into(),
            );
        }
        total
    } else {
        if h.contains_key("content-range") {
            return Err("Unexpected partial audio response".into());
        }
        length
    };
    if record.bytes.zip(total).is_some_and(|(a, b)| a != b) {
        return Err("Audio length differs from the catalog".into());
    }
    let total = total.or(record.bytes);
    if total == Some(0) || (total.is_none() && record.sha256.is_none()) {
        return Err("Cannot verify complete audio length or digest".into());
    }

    Ok((etag, total))
}

fn install(
    library: &mut AudioLibrary,
    dir: &Path,
    agent: &Agent,
    record: &Recording,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> StoreResult<(i64, String)> {
    let path = dir.join("audio.part");
    let meta = dir.join("partial.json");
    let saved = read_partial(&meta)?;
    let mut part = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    let offset = part.metadata()?.len();
    let (mut url, mut resp, mut ranged) = response(agent, record, saved.as_ref(), offset)?;
    if ranged && resp.status().as_u16() == 416 {
        (url, resp, ranged) = response(agent, record, None, 0)?;
    }
    let (etag, total) = validate_response(&resp, record, saved.as_ref(), &meta, offset, ranged)?;
    let known = match (&record.sha256, &etag) {
        (Some(sha), _) => Some(sha.clone()),
        (None, Some(tag)) => {
            library.previous_digest(record.surah, &record.recitation.code, &url, tag)?
        }
        _ => None,
    };
    if let Some(sha) = known {
        let asset = library.asset(&sha);
        if asset.is_file() {
            let mut file = File::open(asset)?;
            let size = file.metadata()?.len();
            if total.is_none_or(|n| size == n) && digest(&mut file)? == sha {
                drop(part);
                fs::remove_file(&path)?;
                if meta.try_exists()? {
                    fs::remove_file(&meta)?;
                }
                return register(library, record, sha, &url, etag.as_deref());
            }
        }
    }

    if resp.status().as_u16() == 200 {
        part.set_len(0)?;
        part.sync_all()?;
        let state = Partial {
            url: url.clone(),
            etag: etag.clone(),
            total,
            sha256: record.sha256.clone(),
        };
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file_mut(), &state)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&meta)?;
        sync_directory(dir)?;
    }
    copy_audio(&mut part, resp.body_mut(), total, progress)?;
    let sha = digest(&mut part)?;
    if record.sha256.as_ref().is_some_and(|v| v != &sha) {
        fs::remove_file(&meta)?;
        return Err("Audio SHA-256 mismatch".into());
    }
    check_audio(part.try_clone()?)?;
    part.sync_all()?;
    drop(part);
    let assets = library.root.join("assets");
    create_directory(&assets)?;
    sync_directory(&library.root)?;
    fs::rename(&path, library.asset(&sha))?;
    sync_directory(&assets)?;
    fs::remove_file(meta)?;
    register(library, record, sha, &url, etag.as_deref())
}

fn copy_audio(
    part: &mut File,
    body: &mut Body,
    total: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> StoreResult<()> {
    let start = part.seek(io::SeekFrom::End(0))?;
    progress(start, total);
    let mut received = start;
    let mut reader = body.as_reader();
    let mut buffer = [0u8; 32 * 1024];
    let mut reported = start;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        received += n as u64;
        if total.is_some_and(|v| received > v) {
            return Err("Audio exceeds the expected length".into());
        }
        part.write_all(&buffer[..n])?;
        if received - reported >= 1024 * 1024 {
            progress(received, total);
            reported = received;
        }
    }
    if total.is_some_and(|n| n != received) {
        return Err("Incomplete audio. Repeat the download to continue.".into());
    }
    Ok(())
}

// Probe the original MP3 and read an audio packet without requiring mpv.
fn check_audio(file: File) -> StoreResult<()> {
    use symphonia::core::{codecs::CODEC_TYPE_MP3, io::MediaSourceStream, probe::Hint};
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut audio = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            source,
            &Default::default(),
            &Default::default(),
        )?
        .format;
    if !audio
        .default_track()
        .is_some_and(|t| t.codec_params.codec == CODEC_TYPE_MP3)
    {
        return Err("Downloaded audio is not MP3".into());
    }
    audio.next_packet()?;
    Ok(())
}

fn register(
    library: &mut AudioLibrary,
    record: &Recording,
    sha: String,
    url: &str,
    etag: Option<&str>,
) -> StoreResult<(i64, String)> {
    let set = &record.recitation;
    let manifest = Manifest {
        schema_version: 1,
        surah: record.surah.number(),
        provider: "mp3quran".into(),
        id: set.code.clone(),
        reciter: set.reciter.name.clone(),
        format: "mp3".into(),
        sha256: sha.clone(),
        attribution: format!(
            "MP3Quran · {} · {}\n{}\nhttps://apiquran.mp3quran.net/eng/privacy/",
            set.style,
            set.riwayahs.join(", "),
            url
        ),
    };
    let id = library.register(&manifest, url, etag)?;
    Ok((id, sha))
}

#[cfg(test)]
pub(crate) mod tests;
