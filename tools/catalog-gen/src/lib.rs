//! Build the built-in Saleh catalog from the MP3Quran v4 API.
//!
//! The output is deterministic for the same API responses and `now`: entries
//! are sorted by ID, names merge every requested language, and the root's
//! `sequence` only rises when the content changes or the catalog nears expiry.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use saleh_catalog::verify::sha256_hex;
use saleh_catalog::{Expect, Timestamp, load_file, parse_root};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

pub const SHARD: &str = "mp3quran/recitations.json";
pub const TERMS_URL: &str = "https://apiquran.mp3quran.net/eng/privacy/";
const DAY: i64 = 86_400;
/// How long a published root stays valid.
pub const VALID_DAYS: i64 = 30;
/// Publish again when fewer days than this remain before `expires`.
pub const RENEW_DAYS: i64 = 7;

#[derive(Debug, Deserialize)]
pub struct Reciter {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Riwayah {
    #[serde(default)]
    pub code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Coverage {
    pub surahs: Vec<u16>,
}

#[derive(Debug, Deserialize)]
pub struct Set {
    pub code: Option<String>,
    pub reciter: Reciter,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub riwayahs: Vec<Riwayah>,
    pub coverage: Coverage,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

/// Where MP3Quran responses come from.
pub trait Source {
    /// All reciters, with names in `language`.
    fn reciters(&mut self, language: &str) -> Result<Vec<Reciter>, String>;
    /// All sets of one reciter.
    fn recitations(&mut self, reciter: &str) -> Result<Vec<Set>, String>;
}

/// Saved responses: `reciters.LANG.json` and `recitations/RECITER.json`.
pub struct Fixture(pub PathBuf);

fn read<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice::<Envelope<T>>(&bytes)
        .map(|e| e.data)
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl Source for Fixture {
    fn reciters(&mut self, language: &str) -> Result<Vec<Reciter>, String> {
        read(&self.0.join(format!("reciters.{language}.json")))
    }

    fn recitations(&mut self, reciter: &str) -> Result<Vec<Set>, String> {
        read(&self.0.join("recitations").join(format!("{reciter}.json")))
    }
}

/// The live API at `https://api.mp3quran.net/v4`.
pub struct Live {
    agent: ureq::Agent,
    endpoint: String,
    pause: Duration,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(30)))
                .max_redirects(0)
                .user_agent("saleh-catalog-gen")
                .build()
                .into(),
            endpoint: "https://api.mp3quran.net/v4".into(),
            pause: Duration::from_millis(100),
        }
    }
}

impl Live {
    fn get<T: DeserializeOwned>(
        &self,
        route: &str,
        params: &[(&str, &str)],
        language: &str,
    ) -> Result<T, String> {
        let url = format!("{}/{route}", self.endpoint);
        let mut last = String::new();
        for attempt in 0..4u32 {
            if attempt > 0 {
                thread::sleep(Duration::from_secs(2u64.pow(attempt)));
            }
            thread::sleep(self.pause);
            let mut request = self.agent.get(&url).header("Accept-Language", language);
            for (key, value) in params {
                request = request.query(*key, *value);
            }
            match request.call() {
                Ok(mut response) => {
                    let body = response
                        .body_mut()
                        .with_config()
                        .limit(16 * 1024 * 1024)
                        .read_to_vec()
                        .map_err(|e| format!("{url}: {e}"))?;
                    return serde_json::from_slice::<Envelope<T>>(&body)
                        .map(|e| e.data)
                        .map_err(|e| format!("{url}: {e}"));
                }
                Err(error) => last = format!("{url}: {error}"),
            }
        }
        Err(last)
    }
}

impl Source for Live {
    fn reciters(&mut self, language: &str) -> Result<Vec<Reciter>, String> {
        self.get("reciters", &[("all", "true")], language)
    }

    fn recitations(&mut self, reciter: &str) -> Result<Vec<Set>, String> {
        self.get(
            "recitations",
            &[("all", "true"), ("reciter", reciter)],
            "en",
        )
    }
}

pub struct Options {
    /// Languages for names; the first one lists the reciters.
    pub languages: Vec<String>,
    pub now: i64,
    /// The root published last time, to keep or raise its `sequence`.
    pub previous: Option<Vec<u8>>,
    pub mirrors: Vec<String>,
}

#[derive(Debug)]
pub struct Output {
    pub root: Vec<u8>,
    pub shard: Vec<u8>,
    pub sequence: u64,
    pub entries: usize,
    /// False when the previous root still holds and nothing changed.
    pub changed: bool,
}

fn entry_id(code: &str) -> Option<String> {
    let id: String = code
        .chars()
        .map(|c| match c {
            'A'..='Z' => c.to_ascii_lowercase(),
            'a'..='z' | '0'..='9' | '-' => c,
            _ => '-',
        })
        .collect();
    let id = id.trim_matches('-').to_owned();
    (!id.is_empty() && id.len() <= 64).then_some(id)
}

fn surah_list(mut surahs: Vec<u16>) -> Option<String> {
    surahs.retain(|s| (1..=114).contains(s));
    surahs.sort_unstable();
    surahs.dedup();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < surahs.len() {
        let start = surahs[i];
        let mut end = start;
        while i + 1 < surahs.len() && surahs[i + 1] == end + 1 {
            i += 1;
            end += 1;
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
        i += 1;
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

fn token(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn pretty(value: &Value) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).expect("JSON value");
    bytes.push(b'\n');
    bytes
}

/// Build the shard of recitation entries.
pub fn shard(source: &mut dyn Source, languages: &[String]) -> Result<(Vec<u8>, usize), String> {
    let primary = languages.first().ok_or("no language given")?;
    let mut names: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    for language in languages {
        for reciter in source.reciters(language)? {
            let name = reciter.name.trim();
            if !name.is_empty() {
                names
                    .entry(reciter.code.clone())
                    .or_default()
                    .insert(language.clone(), json!(name));
            }
        }
    }
    let codes: Vec<String> = {
        let mut codes: Vec<String> = source
            .reciters(primary)?
            .into_iter()
            .map(|r| r.code)
            .collect();
        codes.sort();
        codes.dedup();
        codes
    };
    let mut items = Vec::new();
    let mut ids = HashSet::new();
    for code in codes {
        let Some(name) = names.get(&code).filter(|n| !n.is_empty()) else {
            continue;
        };
        let mut sets = source.recitations(&code)?;
        sets.sort_by(|a, b| a.code.cmp(&b.code));
        for set in sets {
            let Some(set_code) = set.code.as_deref() else {
                continue;
            };
            if set.reciter.code != code || !set_code.starts_with(&format!("{code}/")) {
                return Err(format!("set {set_code} does not belong to reciter {code}"));
            }
            let Some(id) = entry_id(set_code) else {
                continue;
            };
            let Some(surahs) = surah_list(set.coverage.surahs) else {
                continue;
            };
            if !ids.insert(id.clone()) {
                return Err(format!("two sets map to entry ID {id}"));
            }
            let mut item = Map::new();
            item.insert("kind".into(), json!("recitation"));
            item.insert("id".into(), json!(id));
            item.insert("reciter".into(), json!({"name": name}));
            if let Some(style) = token(set.style.as_deref()) {
                item.insert("style".into(), json!(style));
            }
            if let [riwayah] = set.riwayahs.as_slice() {
                if let Some(code) = token(riwayah.code.as_deref()) {
                    item.insert("riwayah".into(), json!(code));
                }
            }
            item.insert("surahs".into(), json!(surahs));
            item.insert(
                "source".into(),
                json!({"provider": "mp3quran", "code": set_code}),
            );
            item.insert(
                "rights".into(),
                json!({"stream": "allowed", "download": "allowed", "redistribute": "unknown"}),
            );
            item.insert(
                "attribution".into(),
                json!({"publisher": "MP3Quran", "terms_url": TERMS_URL}),
            );
            items.push(Value::Object(item));
        }
    }
    if items.is_empty() {
        return Err("MP3Quran returned no recitations".into());
    }
    let count = items.len();
    let shard = json!({"schema": saleh_catalog::SCHEMA, "items": items});
    Ok((pretty(&shard), count))
}

fn root(shard: &[u8], sequence: u64, updated: i64, mirrors: &[String]) -> Vec<u8> {
    let mut root = json!({
        "schema": saleh_catalog::SCHEMA,
        "id": "saleh",
        "title": {"ar": "فهرس صالح", "en": "Saleh catalog", "id": "Katalog Saleh"},
        "description": {
            "en": "Recitations from MP3Quran, updated daily.",
            "id": "Tilawah dari MP3Quran, diperbarui setiap hari."
        },
        "publisher": {"name": "Saleh", "url": "https://github.com/upiksaleh/saleh-catalog"},
        "sequence": sequence,
        "updated": Timestamp::from_unix(updated).as_str(),
        "expires": Timestamp::from_unix(updated + VALID_DAYS * DAY).as_str(),
        "media_hosts": ["mp3quran.net"],
        "sections": [{
            "id": "mp3quran",
            "title": {"ar": "تلاوات MP3Quran", "en": "MP3Quran recitations", "id": "Tilawah MP3Quran"},
            "href": SHARD,
            "sha256": sha256_hex(shard),
            "bytes": shard.len(),
        }]
    });
    if !mirrors.is_empty() {
        root["mirrors"] = json!(mirrors);
    }
    pretty(&root)
}

/// Build the catalog. With a previous root whose content matches and which
/// is not close to expiry, the previous root is returned unchanged.
pub fn build(source: &mut dyn Source, options: &Options) -> Result<Output, String> {
    let (shard, entries) = shard(source, &options.languages)?;
    if let Some(previous) = &options.previous {
        let old = parse_root(previous).map_err(|e| format!("previous root: {e}"))?;
        let root_old = &old.root;
        let updated = root_old.updated.as_ref().map_or(0, |u| u.unix_seconds());
        let same = root(&shard, root_old.sequence, updated, &options.mirrors);
        let fresh = root_old
            .expires
            .as_ref()
            .is_some_and(|e| e.unix_seconds() - options.now > RENEW_DAYS * DAY);
        if same == *previous && fresh {
            return Ok(Output {
                root: same,
                shard,
                sequence: root_old.sequence,
                entries,
                changed: false,
            });
        }
        let sequence = root_old.sequence + 1;
        let updated = options.now.max(updated + 1);
        return Ok(Output {
            root: root(&shard, sequence, updated, &options.mirrors),
            shard,
            sequence,
            entries,
            changed: true,
        });
    }
    Ok(Output {
        root: root(&shard, 1, options.now, &options.mirrors),
        shard,
        sequence: 1,
        entries,
        changed: true,
    })
}

/// Write the catalog to `directory` and check it as Saleh would load it.
/// A signature left from the previous root is removed: sign the new root.
pub fn write(output: &Output, directory: &Path, now: i64) -> Result<(), String> {
    let signature = directory.join("catalog.json.minisig");
    match fs::remove_file(&signature) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", signature.display())),
    }
    let shard_path = directory.join(SHARD);
    let parent = shard_path.parent().expect("shard directory");
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    fs::write(&shard_path, &output.shard).map_err(|e| format!("{}: {e}", shard_path.display()))?;
    let root_path = directory.join("catalog.json");
    fs::write(&root_path, &output.root).map_err(|e| format!("{}: {e}", root_path.display()))?;
    let expect = Expect {
        now,
        ..Expect::default()
    };
    load_file(&root_path, &expect).map_err(|e| format!("generated catalog is invalid: {e}"))?;
    Ok(())
}
