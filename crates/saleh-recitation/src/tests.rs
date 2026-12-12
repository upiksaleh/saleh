use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

fn catalog<B: AsRef<str> + Send + 'static>(
    responses: Vec<(&'static str, u16, B)>,
) -> (Mp3Quran, thread::JoinHandle<()>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v4", server.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for (path, status, body) in responses {
            let (mut socket, _) = server.accept().unwrap();
            let mut request = BufReader::new(&socket).lines().map_while(|s| s.ok());
            assert_eq!(request.next().unwrap(), format!("GET /v4{path} HTTP/1.1"));
            for header in request {
                if header.is_empty() {
                    break;
                }
            }
            let body = body.as_ref();
            write!(socket, "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let agent = Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    let mut api = Mp3Quran::with_agent("en", agent);
    api.endpoint = endpoint;
    (api, worker)
}

fn set(code: &str, surahs: &[u8]) -> Value {
    json!({"code":code,"reciter":{"code":"example","name":"Example"},"style":"murattal",
        "riwayahs":[{"name":"Hafs"}],"coverage":{"surahs":surahs}})
}

const SET: &str = "/recitations/example/r2";
const TRACK: &str = "/recitations/example/r2/surahs/1";
const URL: &str = "https://cdn.mp3quran.net/audio/example/r2/001.mp3";

#[test]
fn reads_catalog_responses_from_mp3quran_v4() {
    let (api, server) = catalog(vec![
        (
            "/reciters?all=true&q=hussary",
            200,
            include_str!("../tests/fixtures/mp3quran-v4/reciters.json"),
        ),
        (
            "/recitations?all=true&reciter=mahmoud-husary",
            200,
            include_str!("../tests/fixtures/mp3quran-v4/recitations.json"),
        ),
        (
            "/recitations/mahmoud-husary/r1",
            200,
            include_str!("../tests/fixtures/mp3quran-v4/recitation.json"),
        ),
        (
            "/recitations/mahmoud-husary/r1/surahs/1",
            200,
            include_str!("../tests/fixtures/mp3quran-v4/surah.json"),
        ),
    ]);
    let one = SurahId::try_from(1).unwrap();
    let hits = api.reciters(Some("hussary")).unwrap();
    assert_eq!(
        hits.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(),
        ["mahmoud-husary", "hussain-sheikh"]
    );
    let sets = api.recitations(&hits[0].code, Some(one)).unwrap();
    assert_eq!(
        sets.iter().map(|set| set.code.as_str()).collect::<Vec<_>>(),
        ["mahmoud-husary/r1", "mahmoud-husary/r2"]
    );
    let track = api.resolve(&sets[0].code, one).unwrap();
    assert_eq!(track.recitation.reciter.name, "Mahmoud Khalil Al-Hussary");
    assert_eq!(track.recitation.style, "murattal");
    assert_eq!(track.recitation.riwayahs, ["Hafs an Asim"]);
    assert_eq!(track.recitation.surahs.len(), 114);
    assert_eq!(track.surah, one);
    assert_eq!(
        track.url.to_string(),
        "https://server13.mp3quran.net/husr/001.mp3"
    );
    assert_eq!(track.bytes, None);
    assert_eq!(track.sha256, None);
    server.join().unwrap();
}

#[test]
fn filters_sets_by_surah_and_normalizes_audio_digests() {
    let one = SurahId::try_from(1).unwrap();
    let second = set("example/r2", &[1, 4]);
    let (api, server) = catalog(vec![
        (
            "/reciters?all=true&q=two%20names",
            200,
            json!({"data":[{"code":"first","name":"Example"},{"code":"example","name":"Example"}]}).to_string(),
        ),
        (
            "/recitations?all=true&reciter=example",
            200,
            json!({"data":[set("example/r1",&[2]),second]}).to_string(),
        ),
        (SET, 200, json!({"data":second}).to_string()),
        (
            TRACK,
            200,
            json!({"data":{"surah":1,"files":{"original":{"url":URL, "bytes":2048,"sha256":"A".repeat(64)}}}}).to_string(),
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
    let (api, server) = catalog(vec![(
        SET,
        200,
        json!({"data":set("example/r2", &[2])}).to_string(),
    )]);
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
        (
            SET,
            200,
            json!({"data":set("example/r1", &[1])}).to_string(),
        ),
        (
            SET,
            200,
            json!({"data":set("example/r2", &[1])}).to_string(),
        ),
        (
            TRACK,
            200,
            json!({"data":{"surah":2,"files":{"original":{"url":URL}}}}).to_string(),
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
        (path, 503, r#"{"error":{"code":"internal"}}"#),
        (path, 200, r#"{"data":{}}"#),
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
