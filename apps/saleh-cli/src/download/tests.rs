use super::*;
use saleh_recitation::{Recitation, Reciter};
use std::{
    io::{BufRead, BufReader},
    net::TcpListener,
    thread,
};
use tempfile::tempdir;

pub(crate) fn silence(frames: usize) -> Vec<u8> {
    // MPEG-1 Layer III, 128 kb/s mono at 44.1 kHz, empty granules.
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0xc4]);
    frame.repeat(frames)
}

struct Reply {
    range: Option<usize>,
    status: u16,
    tag: &'static str,
    length: usize,
    content_range: Option<String>,
    body: Vec<u8>,
}

impl Reply {
    fn full(tag: &'static str, bytes: &[u8]) -> Self {
        Self {
            range: None,
            status: 200,
            tag,
            length: bytes.len(),
            content_range: None,
            body: bytes.into(),
        }
    }
}

fn server(responses: Vec<Reply>) -> (Recording, Agent, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/track.mp3", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let worker = thread::spawn(move || {
        for reply in responses {
            let (mut socket, _) = listener.accept().unwrap();
            let headers: Vec<_> = BufReader::new(&socket)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase())
                .collect();
            if let Some(n) = reply.range {
                assert!(
                    headers.contains(&format!("range: bytes={n}-")),
                    "{headers:?}"
                );
                assert!(headers.iter().any(|s| s == "if-range: \"a\""));
            } else {
                assert!(!headers.iter().any(|s| s.starts_with("range:")));
            }
            write!(
                socket,
                "HTTP/1.1 {} Test\r\nContent-Length: {}\r\nETag: \"{}\"\r\n",
                reply.status, reply.length, reply.tag
            )
            .unwrap();
            if let Some(range) = reply.content_range {
                write!(socket, "Content-Range: {range}\r\n").unwrap();
            }
            write!(socket, "Connection: close\r\n\r\n").unwrap();
            socket.write_all(&reply.body).unwrap();
        }
    });
    let surah = SurahId::try_from(1).unwrap();
    let record = Recording {
        recitation: Recitation {
            code: "example/r1".into(),
            reciter: Reciter {
                code: "example".into(),
                name: "Synthetic silence".into(),
            },
            style: "test".into(),
            riwayahs: vec![],
            surahs: vec![surah],
        },
        url,
        surah,
        bytes: None,
        sha256: None,
    };
    let agent = Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .build()
        .into();
    (record, agent, worker)
}

#[test]
fn resumes_an_interrupted_body_and_retains_both_complete_revisions() {
    let a = silence(18);
    let b = silence(20);
    let split = 4096;
    let responses = vec![
        Reply {
            body: a[..split].into(),
            ..Reply::full("a", &a)
        },
        Reply {
            range: Some(split),
            status: 206,
            content_range: Some(format!("bytes {split}-{}/{}", a.len() - 1, a.len())),
            ..Reply::full("a", &a[split..])
        },
        Reply::full("b", &b),
    ];
    let (mut record, agent, worker) = server(responses);
    let dir = tempdir().unwrap();
    let mut db = AudioLibrary::open(dir.path()).unwrap();
    record.sha256 = Some(format!("{:x}", Sha256::digest(&a)));
    assert!(install(&mut db, dir.path(), &agent, &record, &mut |_, _| {}).is_err());
    assert_eq!(fs::read(dir.path().join("audio.part")).unwrap(), a[..split]);
    assert_eq!(db.list().unwrap(), b"No downloaded recordings.\n");
    let mut db = AudioLibrary::open(dir.path()).unwrap();
    let (a_id, a_sha) = install(&mut db, dir.path(), &agent, &record, &mut |_, _| {}).unwrap();
    record.sha256 = None;
    let (b_id, b_sha) = install(&mut db, dir.path(), &agent, &record, &mut |_, _| {}).unwrap();
    assert_ne!(a_id, b_id);
    assert_eq!(fs::read(db.asset(&a_sha)).unwrap(), a);
    assert_eq!(fs::read(db.asset(&b_sha)).unwrap(), b);
    #[cfg(unix)]
    {
        assert_eq!(
            db.recording(record.surah, Some(a_id)).unwrap().0.sha256,
            a_sha
        );
        assert_eq!(db.recording(record.surah, None).unwrap().0.sha256, b_sha);
    }
    worker.join().unwrap();
}

#[test]
fn ignores_old_partial_on_full_response_and_rejects_a_wrong_range_or_digest() {
    let a = silence(18);
    let b = silence(10);
    let split = 4096;
    let partial = || Reply {
        body: a[..split].into(),
        ..Reply::full("a", &a)
    };
    let responses = vec![
        partial(),
        Reply {
            range: Some(split),
            status: 206,
            content_range: Some(format!("bytes 0-{}/{}", a.len() - 1, a.len())),
            ..Reply::full("a", &a)
        },
        partial(),
        Reply {
            range: Some(split),
            ..Reply::full("b", &b)
        },
        Reply::full("a", &a),
        Reply::full("c", b"ID3broken file"),
    ];
    let (mut record, agent, worker) = server(responses);
    let dir = tempdir().unwrap();
    let mut db = AudioLibrary::open(dir.path()).unwrap();
    let run = |db: &mut AudioLibrary, record: &Recording| {
        install(db, dir.path(), &agent, record, &mut |_, _| {})
    };
    assert!(run(&mut db, &record).is_err());
    assert!(
        run(&mut db, &record)
            .unwrap_err()
            .to_string()
            .contains("Content-Range")
    );
    assert!(run(&mut db, &record).is_err());
    let (_, sha) = run(&mut db, &record).unwrap();
    assert_eq!(fs::read(db.asset(&sha)).unwrap(), b);
    record.sha256 = Some("0".repeat(64));
    assert!(
        run(&mut db, &record)
            .unwrap_err()
            .to_string()
            .contains("SHA-256")
    );
    record.sha256 = None;
    assert!(run(&mut db, &record).is_err());
    #[cfg(unix)]
    assert_eq!(db.recording(record.surah, None).unwrap().0.sha256, sha);
    worker.join().unwrap();
}
