use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

fn catalog(responses: Vec<(&'static str, u16, Value)>) -> (Mp3Quran, thread::JoinHandle<()>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", server.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for (path, status, value) in responses {
            let (mut socket, _) = server.accept().unwrap();
            let mut request = BufReader::new(&socket).lines().map_while(|s| s.ok());
            assert_eq!(request.next().unwrap(), format!("GET {path} HTTP/1.1"));
            for header in request {
                if header.is_empty() {
                    break;
                }
            }
            let body = value.to_string();
            write!(socket, "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let agent = Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    (
        Mp3Quran {
            endpoint,
            agent,
            language: "en".into(),
        },
        worker,
    )
}

fn set(code: &str, surahs: &[u8]) -> Value {
    json!({"code":code,"reciter":{"code":"example","name":"Example"},"style":"murattal",
        "riwayahs":[{"name":"Hafs"}],"coverage":{"surahs":surahs}})
}

const SET: &str = "/recitations/example/r2";
const TRACK: &str = "/recitations/example/r2/surahs/1";
const URL: &str = "https://cdn.mp3quran.net/audio/example/r2/001.mp3";

#[test]
fn returns_all_names_and_resolves_only_the_selected_set_and_surah() {
    let one = SurahId::try_from(1).unwrap();
    let second = set("example/r2", &[1, 4]);
    let (api, server) = catalog(vec![
        (
            "/reciters?all=true&q=two%20names",
            200,
            json!({"data":[{"code":"first","name":"Example"},{"code":"example","name":"Example"}]}),
        ),
        (
            "/recitations?all=true&reciter=example",
            200,
            json!({"data":[set("example/r1",&[2]),second]}),
        ),
        (SET, 200, json!({"data":second})),
        (
            TRACK,
            200,
            json!({"data":{"surah":1,"files":{"original":{"url":URL, "bytes":2048,"sha256":"A".repeat(64)}}}}),
        ),
    ]);
    let hits = api.reciters(Some("two names")).unwrap();
    assert_eq!(
        hits.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(),
        ["first", "example"]
    );
    let choices = api.recitations(&hits[1].code, Some(one)).unwrap();
    assert_eq!(choices.len(), 1);
    let recording = api.resolve(&choices[0].code, one).unwrap();
    assert_eq!(recording.recitation.code, "example/r2");
    assert_eq!(recording.recitation.riwayahs, ["Hafs"]);
    assert_eq!(recording.surah, one);
    assert_eq!(recording.url.to_string(), URL);
    assert_eq!(recording.bytes, Some(2048));
    assert_eq!(recording.sha256.unwrap(), "a".repeat(64));
    server.join().unwrap();
}

#[test]
fn rejects_uncovered_surah_before_requesting_audio_details() {
    let (api, server) = catalog(vec![(SET, 200, json!({"data":set("example/r2",&[2])}))]);
    assert!(matches!(
        api.resolve("example/r2", SurahId::try_from(1).unwrap()),
        Err(CatalogError::OutsideCoverage { .. })
    ));
    server.join().unwrap();
}

#[test]
fn rejects_substituted_recording_identities() {
    let one = SurahId::try_from(1).unwrap();
    let (api, server) = catalog(vec![
        (SET, 200, json!({"data":set("example/r1",&[1])})),
        (SET, 200, json!({"data":set("example/r2",&[1])})),
        (
            TRACK,
            200,
            json!({"data":{"surah":2,"files":{"original":{"url":URL}}}}),
        ),
    ]);
    for _ in 0..2 {
        assert!(matches!(
            api.resolve("example/r2", one),
            Err(CatalogError::Invalid(_))
        ));
    }
    server.join().unwrap();
}

#[test]
fn reports_unavailable_api_and_invalid_responses() {
    let path = "/reciters?all=true";
    let (api, server) = catalog(vec![
        (path, 503, json!({"error":{"code":"internal"}})),
        (path, 200, json!({"data":{}})),
    ]);
    let error = api.reciters(None).unwrap_err().to_string();
    assert!(
        error.contains("503") && error.contains("MP3Quran reciters"),
        "{error}"
    );
    assert!(matches!(
        api.reciters(None),
        Err(CatalogError::Decode { .. })
    ));
    server.join().unwrap();
}

#[test]
fn accepts_provider_https_audio_links() {
    assert!(media_uri(URL).is_ok());
    for url in [
        "file:///example.mp3",
        "http://cdn.mp3quran.net/a.mp3",
        "https://mp3quran.net.example.org/a.mp3",
        "https://example.org/a.mp3",
        "https://user@cdn.mp3quran.net/a.mp3",
        "https://cdn.mp3quran.net:8000/a.mp3",
        "https://cdn.mp3quran.net:invalid/a.mp3",
    ] {
        assert!(media_uri(url).is_err(), "{url}");
    }
}
