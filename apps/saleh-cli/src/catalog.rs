use saleh_recitation::{Mp3Quran, SurahId};
use serde_json::{Value, json};
use std::fmt::Write;

use crate::{profile::StoreResult, tui::Language};

pub(crate) fn online(offline: bool, language: Language) -> StoreResult<Mp3Quran> {
    if offline {
        return Err("MP3Quran requires a network connection. To play an installed recording, use quran play SURAH without --stream.".into());
    }
    let language = match language {
        Language::En => "en",
        Language::Id => "id",
    };
    #[cfg(all(test, unix))]
    if crate::fixture_tests::enabled() {
        return Ok(Mp3Quran::with_agent(
            language,
            ureq::Agent::config_builder()
                .middleware(crate::fixture_tests::replay)
                .build()
                .into(),
        ));
    }
    Ok(Mp3Quran::new(language))
}

fn document(key: &str, rows: Vec<Value>) -> StoreResult<Vec<u8>> {
    let mut out =
        serde_json::to_vec(&json!({"schema_version":1, "provider":"mp3quran", key: rows}))?;
    out.push(b'\n');
    Ok(out)
}

pub(crate) fn reciters(api: &Mp3Quran, query: Option<&str>, json: bool) -> StoreResult<Vec<u8>> {
    let hits = api.reciters(query)?;
    if json {
        return document(
            "reciters",
            hits.iter()
                .map(|r| json!({"code":r.code,"name":r.name}))
                .collect(),
        );
    }
    if hits.is_empty() {
        return Ok(b"No matching MP3Quran reciters.\n".to_vec());
    }
    let mut out = String::new();
    for r in hits {
        writeln!(out, "{}  {}", r.code, r.name)?;
    }
    Ok(out.into_bytes())
}

pub(crate) fn recitations(
    api: &Mp3Quran,
    reciter: &str,
    surah: Option<SurahId>,
    json: bool,
) -> StoreResult<Vec<u8>> {
    let sets = api.recitations(reciter, surah)?;
    if json {
        return document("recitations", sets.iter().map(|s| json!({
            "code":s.code, "reciter":s.reciter.code, "style":s.style,
            "riwayahs":s.riwayahs, "surahs":s.surahs.iter().map(|s| s.number()).collect::<Vec<_>>()
        })).collect());
    }
    if sets.is_empty() {
        return Ok(b"No matching MP3Quran recitations.\n".to_vec());
    }
    let mut out = String::new();
    for set in sets {
        let coverage = if set.surahs.len() == 114 {
            "all 114".to_owned()
        } else {
            set.surahs
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        writeln!(
            out,
            "{}  {} · {} · {} · surahs: {}",
            set.code,
            set.reciter.name,
            set.style,
            set.riwayahs.join(", "),
            coverage
        )?;
    }
    Ok(out.into_bytes())
}
