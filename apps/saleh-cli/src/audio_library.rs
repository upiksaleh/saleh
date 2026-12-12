use std::fmt::Write;
use std::fs;
use std::fs::File;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use saleh_reader::SurahId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::profile::{StoreResult, create_directory};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Manifest {
    pub schema_version: u32,
    pub surah: u8,
    pub provider: String,
    pub id: String,
    pub reciter: String,
    pub attribution: String,
    pub format: String,
    pub sha256: String,
}

pub(crate) fn digest(file: &mut File) -> io::Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    file.rewind()?;
    Ok(format!("{:x}", hash.finalize()))
}

impl Manifest {
    fn validate(&self, surah: SurahId) -> StoreResult<()> {
        if self.schema_version != 1
            || self.surah != surah.number()
            || [&self.provider, &self.id, &self.reciter, &self.attribution]
                .iter()
                .any(|v| v.trim().is_empty())
            || !matches!(self.format.as_str(), "wav" | "mp3")
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(format!("Invalid recording metadata for surah {surah}").into());
        }
        Ok(())
    }
}

pub(crate) struct RecordingEntry {
    pub installation: Option<i64>,
    pub surah: SurahId,
    pub reciter: String,
    pub code: String,
    pub digest: String,
    pub active: bool,
    pub available: bool,
}

#[derive(Debug)]
pub(crate) struct RevisionChanged;

impl std::fmt::Display for RevisionChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recording revision changed. Use --from-start to play this revision from the beginning.")
    }
}

impl std::error::Error for RevisionChanged {}

pub(crate) struct AudioLibrary {
    pub root: PathBuf,
    db: Connection,
}

impl AudioLibrary {
    pub fn open(profile: &Path) -> StoreResult<Self> {
        create_directory(profile)?;
        let mut db = Connection::open(profile.join("recordings.sqlite3"))?;
        db.pragma_update(None, "synchronous", "FULL")?;
        let version =
            |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0));
        if version(&db)? == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if version(&tx)? == 0 {
                if tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                    r.get::<_, bool>(0)
                })? {
                    return Err("Unrecognized recording database".into());
                }
                tx.execute_batch(
                    "CREATE TABLE installations (
                    id INTEGER PRIMARY KEY, surah INTEGER NOT NULL, code TEXT NOT NULL,
                    digest TEXT NOT NULL, manifest TEXT NOT NULL, url TEXT NOT NULL, etag TEXT,
                    active INTEGER NOT NULL DEFAULT 0, UNIQUE(surah,code,digest));
                    CREATE UNIQUE INDEX active_surah ON installations(surah) WHERE active=1;
                    CREATE TABLE positions(provider TEXT NOT NULL, item TEXT NOT NULL,
                    surah INTEGER NOT NULL, digest TEXT NOT NULL, ms INTEGER NOT NULL CHECK(ms>=0),
                    PRIMARY KEY(provider,item,surah,digest));
                    PRAGMA user_version=1;",
                )?;
            }
            tx.commit()?;
        }
        if version(&db)? != 1 {
            return Err("Unsupported recording database version".into());
        }
        Ok(Self {
            root: profile.join("recordings"),
            db,
        })
    }

    pub fn asset(&self, digest: &str) -> PathBuf {
        self.root.join("assets").join(format!("{digest}.mp3"))
    }

    pub fn register(
        &mut self,
        record: &Manifest,
        url: &str,
        etag: Option<&str>,
    ) -> StoreResult<i64> {
        record.validate(SurahId::try_from(u16::from(record.surah))?)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE installations SET active=0 WHERE surah=?1 AND active=1",
            [record.surah],
        )?;
        let id = tx.query_row(
            "INSERT INTO installations (surah,code,digest,manifest,url,etag,active)
            VALUES (?1,?2,?3,?4,?5,?6,1) ON CONFLICT(surah,code,digest) DO UPDATE SET
            active=1, manifest=excluded.manifest,url=excluded.url,etag=excluded.etag RETURNING id",
            params![
                record.surah,
                record.id,
                record.sha256,
                serde_json::to_string(record)?,
                url,
                etag
            ],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn previous_digest(
        &self,
        surah: SurahId,
        code: &str,
        url: &str,
        etag: &str,
    ) -> StoreResult<Option<String>> {
        Ok(self.db.query_row("SELECT digest FROM installations WHERE surah=?1 AND code=?2 AND url=?3 AND etag=?4",
            params![surah.number(),code,url,etag],|r|r.get(0)).optional()?)
    }

    fn downloads(&self) -> StoreResult<Vec<RecordingEntry>> {
        let mut query = self.db.prepare(
            "SELECT id,surah,code,digest,active,manifest FROM installations ORDER BY surah,id",
        )?;
        let mut rows = query.query([])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let digest: String = row.get(3)?;
            let manifest: Manifest = serde_json::from_str(&row.get::<_, String>(5)?)?;
            entries.push(RecordingEntry {
                installation: Some(row.get(0)?),
                surah: SurahId::try_from(row.get::<_, u16>(1)?)?,
                reciter: manifest.reciter,
                code: row.get(2)?,
                available: self.asset(&digest).is_file(),
                active: row.get(4)?,
                digest,
            });
        }
        Ok(entries)
    }

    pub fn local_entries(profile: &Path) -> StoreResult<Vec<RecordingEntry>> {
        let mut entries = if profile.join("recordings.sqlite3").try_exists()? {
            Self::open(profile)?.downloads()?
        } else {
            Vec::new()
        };
        let root = profile.join("recordings");
        if root.try_exists()? {
            for item in fs::read_dir(&root)? {
                let dir = item?.path();
                let Some(surah) = dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u16>().ok())
                    .and_then(|n| SurahId::try_from(n).ok())
                else {
                    continue;
                };
                if dir != root.join(surah.to_string())
                    || entries.iter().any(|r| r.surah == surah && r.active)
                {
                    continue;
                }
                let manifest = dir.join("manifest.json");
                if !manifest.is_file() {
                    continue;
                }
                let record = fs::read(manifest)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
                    .filter(|r| r.validate(surah).is_ok());
                let available = record
                    .as_ref()
                    .is_some_and(|r| dir.join(format!("audio.{}", r.format)).is_file());
                let (reciter, code, digest) = record
                    .map(|r| (r.reciter, r.id, r.sha256))
                    .unwrap_or_default();
                entries.push(RecordingEntry {
                    installation: None,
                    surah,
                    reciter,
                    code,
                    digest,
                    active: true,
                    available,
                });
            }
        }
        entries.sort_by_key(|r| (r.surah, r.installation));
        Ok(entries)
    }

    pub fn list(&self) -> StoreResult<Vec<u8>> {
        let mut list = String::new();
        for r in self.downloads()? {
            let state = match (r.active, r.available) {
                (true, true) => "active",
                (false, true) => "available",
                (true, false) => "active, file missing",
                (false, false) => "file missing",
            };
            writeln!(
                list,
                "{}  surah {}  {}  SHA-256 {}  {state}",
                r.installation.expect("download has an installation ID"),
                r.surah,
                r.code,
                r.digest
            )?;
        }
        if list.is_empty() {
            list.push_str("No downloaded recordings.\n");
        }
        Ok(list.into_bytes())
    }

    #[cfg(unix)]
    pub fn recording(
        &self,
        surah: SurahId,
        installation: Option<i64>,
    ) -> StoreResult<(Manifest, File)> {
        let stored: Option<(String, String, String)> = self
            .db
            .query_row(
                "SELECT manifest,code,digest FROM installations WHERE surah=?1
            AND ((?2 IS NULL AND active=1) OR id=?2)",
                params![surah.number(), installation],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (record, path) = if let Some((json, code, sha)) = stored {
            let record: Manifest = serde_json::from_str(&json)?;
            record.validate(surah)?;
            if record.id != code
                || record.sha256 != sha
                || record.provider != "mp3quran"
                || record.format != "mp3"
            {
                return Err("Installed recording metadata differs from its registration".into());
            }
            let path = self.asset(&record.sha256);
            (record, path)
        } else {
            if let Some(id) = installation {
                return Err(format!("No installation {id} for surah {surah}").into());
            }
            let dir = self.root.join(surah.to_string());
            let manifest = dir.join("manifest.json");
            let bytes = fs::read(&manifest).map_err(|e| {
                format!(
                    "Cannot open {}: {e}. Install the local recording or run quran download.",
                    manifest.display()
                )
            })?;
            let record: Manifest = serde_json::from_slice(&bytes)?;
            record.validate(surah)?;
            let path = dir.join(format!("audio.{}", record.format));
            (record, path)
        };
        if !path.is_file() {
            return Err(format!("Recording file missing: {}", path.display()).into());
        }
        let mut file = File::open(&path)?;
        if digest(&mut file)? != record.sha256 {
            return Err(format!(
                "Recording digest mismatch: {}. Restore the original file.",
                path.display()
            )
            .into());
        }
        Ok((record, file))
    }

    #[cfg(unix)]
    pub fn position(
        &self,
        provider: &str,
        item: &str,
        surah: u8,
        digest: &str,
    ) -> StoreResult<u64> {
        let row = self
            .db
            .query_row(
                "SELECT digest,ms FROM positions WHERE provider=?1 AND item=?2 AND surah=?3
            ORDER BY (digest=?4) DESC, ms DESC LIMIT 1",
                params![provider, item, surah, digest],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)),
            )
            .optional()?;
        match row {
            Some((saved, ms)) if saved == digest => Ok(ms),
            Some((_, ms)) if ms > 0 => Err(RevisionChanged.into()),
            _ => Ok(0),
        }
    }

    #[cfg(unix)]
    pub fn save(
        &self,
        provider: &str,
        item: &str,
        surah: u8,
        digest: &str,
        ms: u64,
    ) -> StoreResult<()> {
        self.db.execute(
            "INSERT INTO positions(provider,item,surah,digest,ms) VALUES (?1,?2,?3,?4,?5)
            ON CONFLICT(provider,item,surah,digest) DO UPDATE SET ms=excluded.ms",
            params![provider, item, surah, digest, ms],
        )?;
        Ok(())
    }
}
