//! Turning a catalog entry into something the player can open.

use std::time::Duration;

use saleh_catalog::source::{MediaFile, media_uri};
use saleh_catalog::url::{HttpsUrl, host_allowed};
use saleh_catalog::{Catalog, Entry};

use crate::audio_library::PlaybackRecord;
use crate::playback::StreamTrack;
use crate::profile::StoreResult;

/// The track for a direct media file of `entry`, before redirects are checked.
pub(crate) fn media_track(
    catalog: &Catalog,
    entry: &Entry,
    file: MediaFile,
    language: &str,
) -> StoreResult<StreamTrack> {
    let surah = file
        .surah
        .ok_or_else(|| format!("{} names no surah, so it cannot be played yet", entry.id()))?;
    let reciter = match entry {
        Entry::Recitation(e) => e.reciter.name.get(language).to_owned(),
        Entry::Recording(e) => e
            .reciter
            .as_ref()
            .map(|r| r.name.get(language).to_owned())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let record = file.sha256.as_ref().map(|digest| PlaybackRecord {
        provider: "catalog".into(),
        item: file.item.clone(),
        surah,
        digest: digest.clone(),
        reciter: reciter.clone(),
        streaming: true,
    });
    let attribution = format!(
        "{} · {}",
        entry.title(language),
        catalog.root.publisher.name
    );
    Ok(StreamTrack {
        url: file.url.as_str().parse()?,
        surah,
        reciter,
        source: file.item,
        attribution,
        record,
    })
}

/// Check every redirect of `track` against the catalog's media hosts.
pub(crate) fn follow_redirects(
    mut track: StreamTrack,
    media_hosts: &[String],
) -> StoreResult<StreamTrack> {
    let url = final_url(&track.url.to_string(), media_hosts)?;
    track.url = url.parse()?;
    Ok(track)
}

/// Follow redirects with HEAD requests so every hop is checked against the
/// catalog's media hosts before the player opens the stream.
fn final_url(url: &str, media_hosts: &[String]) -> StoreResult<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut current = url.to_owned();
    for _ in 0..6 {
        media_uri(&current, media_hosts)?;
        let response = match agent.head(&current).call() {
            Ok(response) => response,
            Err(_) => return Ok(current),
        };
        if !response.status().is_redirection() {
            return Ok(current);
        }
        let Some(location) = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
        else {
            return Ok(current);
        };
        current = if location.starts_with('/') {
            let host = HttpsUrl::parse(&current)?.host().to_owned();
            format!("https://{host}{location}")
        } else {
            location.to_owned()
        };
        if !host_allowed(
            HttpsUrl::parse(&current)
                .map(|u| u.host().to_owned())
                .unwrap_or_default()
                .as_str(),
            media_hosts,
        ) {
            return Err(format!(
                "{url} redirects to {current}, which is not one of the catalog's media hosts"
            )
            .into());
        }
    }
    Err(format!("{url} redirects too many times").into())
}
