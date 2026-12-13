use std::path::Path;

use saleh_catalog::source::{Play, SourceError, Step, media_uri, playlist, resolve};
use saleh_catalog::{Catalog, parse_root};
use saleh_quran::SurahId;
use serde_json::Value;

fn surah(n: u16) -> SurahId {
    SurahId::try_from(n).unwrap()
}

fn inline() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/inline/catalog.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn catalog(value: &Value) -> Catalog {
    let document = parse_root(&serde_json::to_vec(value).unwrap()).unwrap();
    Catalog::assemble(document, Vec::new()).unwrap()
}

#[test]
fn hands_provider_entries_to_the_provider_with_its_identity() {
    let play = resolve(&catalog(&inline()), "husary-murattal", Some(surah(18))).unwrap();
    assert_eq!(
        play,
        Play::Provider {
            provider: "mp3quran".into(),
            code: "mahmoud-husary/r1".into(),
            surah: surah(18),
        }
    );
}

#[test]
fn resolves_direct_media_with_the_catalog_identity() {
    let Play::Media(file) = resolve(&catalog(&inline()), "ayat-kursi", None).unwrap() else {
        panic!("expected a file");
    };
    assert_eq!(
        file.url.as_str(),
        "https://github.com/example/saleh-catalog-ahmad/releases/download/pilihan-v1/002255.mp3"
    );
    assert_eq!(file.item, "contoh-ahmad:ayat-kursi");
    assert_eq!(
        file.sha256.as_deref(),
        Some("eff84595821c1ddaf94700076134e3d2ff4381e25a1a6a805eea82c886757043")
    );
    assert_eq!(file.surah, Some(surah(2)));
}

#[test]
fn fills_file_patterns_and_per_surah_assets() {
    let catalog = catalog(&inline());
    let Play::Media(file) = resolve(&catalog, "ahmad-juz-amma", Some(surah(78))).unwrap() else {
        panic!("expected a file");
    };
    assert!(file.url.as_str().ends_with("/juz-amma-v1/078.mp3"));
    assert_eq!(file.bytes, Some(3_145_728));
    assert_eq!(file.item, "contoh-ahmad:ahmad-juz-amma");

    let Play::Media(file) = resolve(&catalog, "ahmad-juz-amma", Some(surah(114))).unwrap() else {
        panic!("expected a file");
    };
    assert!(file.url.as_str().ends_with("/114.mp3"));
    assert_eq!(file.sha256, None);

    assert_eq!(
        resolve(&catalog, "ahmad-juz-amma", Some(surah(2))),
        Err(SourceError::OutsideCoverage {
            entry: "ahmad-juz-amma".into(),
            surah: 2
        })
    );
    assert!(matches!(
        resolve(&catalog, "ahmad-juz-amma", None),
        Err(SourceError::NeedsSurah { .. })
    ));
}

#[test]
fn prefers_the_by_surah_map_over_the_pattern() {
    let mut value = inline();
    value["items"][1]["files"]["by_surah"] = serde_json::json!({"78": "an-naba.mp3"});
    let Play::Media(file) = resolve(&catalog(&value), "ahmad-juz-amma", Some(surah(78))).unwrap()
    else {
        panic!("expected a file");
    };
    assert!(file.url.as_str().ends_with("/juz-amma-v1/an-naba.mp3"));
}

#[test]
fn rejects_media_hosts_outside_the_catalog_list() {
    let hosts = vec!["github.com".to_owned()];
    assert!(media_uri("https://objects.github.com/a.mp3", &hosts).is_ok());
    for bad in [
        "https://evil.example/a.mp3",
        "https://github.com.evil.example/a.mp3",
        "http://github.com/a.mp3",
        "https://user@github.com/a.mp3",
    ] {
        assert!(
            matches!(media_uri(bad, &hosts), Err(SourceError::Media { .. })),
            "{bad}"
        );
    }
}

#[test]
fn refuses_entries_that_forbid_streaming_or_cannot_play() {
    let mut value = inline();
    value["items"][2]["rights"]["stream"] = "forbidden".into();
    let catalog = catalog(&value);
    assert!(matches!(
        resolve(&catalog, "ayat-kursi", None),
        Err(SourceError::StreamForbidden { .. })
    ));
    assert!(matches!(
        resolve(&catalog, "hafalan", None),
        Err(SourceError::NotPlayable { kind: "verses", .. })
    ));
    assert!(matches!(
        resolve(&catalog, "missing", None),
        Err(SourceError::NoSuchEntry { .. })
    ));
}

#[test]
fn lists_the_steps_of_a_collection() {
    let steps = playlist(&catalog(&inline()), "jumat").unwrap();
    assert_eq!(
        steps[1],
        Step {
            catalog: Some("saleh".into()),
            entry: "mishari-alafasy-r1".into(),
            surahs: vec![surah(112), surah(113), surah(114)],
        }
    );
    assert!(steps[2].surahs.is_empty());
    assert!(playlist(&catalog(&inline()), "ayat-kursi").is_none());
}
