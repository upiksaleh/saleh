//! `catalogs.sqlite3` in the profile: what the user added and what they
//! trust. Cached copies live in the cache directory and may be cleared.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use saleh_catalog::{Entry, Trust};

use crate::profile::{StoreResult, create_directory};

/// Where a catalog comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    /// Built into Saleh and signed by the built-in key.
    Builtin,
    /// One or more HTTPS URLs: the primary first, then mirrors.
    Url,
    /// A root file on this computer.
    File,
    /// My catalog: entries the user saved, kept in this file.
    Mine,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Url => "url",
            Self::File => "file",
            Self::Mine => "mine",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "builtin" => Some(Self::Builtin),
            "url" => Some(Self::Url),
            "file" => Some(Self::File),
            "mine" => Some(Self::Mine),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Record {
    pub(crate) id: String,
    /// What the user typed: a URL, `gh:owner/repo` or an absolute path.
    pub(crate) source: String,
    pub(crate) kind: Kind,
    /// Download locations (URL kinds) or the root path (file kind).
    pub(crate) locations: Vec<String>,
    pub(crate) title: String,
    pub(crate) trust: Trust,
    /// Pinned minisign public key (base64), if the catalog is signed.
    pub(crate) public_key: Option<String>,
    /// Highest `sequence` accepted.
    pub(crate) sequence: u64,
    /// `(url, etag)` of the last download.
    pub(crate) etag: Option<(String, String)>,
    /// URL whose copy is in the cache.
    pub(crate) cached_url: Option<String>,
    pub(crate) added_at: i64,
    /// Last successful download or 304, in Unix seconds.
    pub(crate) fetched_at: Option<i64>,
}

pub(crate) struct Store {
    db: Connection,
}

const VERSION: i32 = 2;
pub(crate) const FILE: &str = "catalogs.sqlite3";

impl Store {
    pub(crate) fn open(profile: &Path) -> StoreResult<Self> {
        create_directory(profile)?;
        let mut db = Connection::open(profile.join(FILE))?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > VERSION {
            return Err(
                format!("catalogs.sqlite3 uses schema {version}; update Saleh to read it").into(),
            );
        }
        if version < 1 {
            tx.execute_batch(
                "CREATE TABLE catalogs (
                    id TEXT PRIMARY KEY,
                    source TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    locations TEXT NOT NULL,
                    title TEXT NOT NULL,
                    trust TEXT NOT NULL,
                    public_key TEXT,
                    sequence INTEGER NOT NULL,
                    etag_url TEXT,
                    etag TEXT,
                    cached_url TEXT,
                    added_at INTEGER NOT NULL,
                    fetched_at INTEGER
                 );",
            )?;
        }
        if version < 2 {
            tx.execute_batch(
                "CREATE TABLE mine (
                    id TEXT PRIMARY KEY,
                    entry TEXT NOT NULL,
                    position INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                 );
                 PRAGMA user_version = 2;",
            )?;
        }
        tx.commit()?;
        Ok(Self { db })
    }

    pub(crate) fn list(&self) -> StoreResult<Vec<Record>> {
        let mut statement = self.db.prepare(&format!("{SELECT} ORDER BY id"))?;
        let rows = statement.query_map([], row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub(crate) fn get(&self, id: &str) -> StoreResult<Option<Record>> {
        Ok(self
            .db
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?)
    }

    /// Add a catalog, or replace it with a new source and key.
    pub(crate) fn put(&self, record: &Record) -> StoreResult<()> {
        let (etag_url, etag) = record.etag.clone().unzip();
        self.db.execute(
            "INSERT OR REPLACE INTO catalogs (id, source, kind, locations, title, trust,
                public_key, sequence, etag_url, etag, cached_url, added_at, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                record.id,
                record.source,
                record.kind.as_str(),
                serde_json::to_string(&record.locations)?,
                record.title,
                record.trust.as_str(),
                record.public_key,
                i64::try_from(record.sequence)?,
                etag_url,
                etag,
                record.cached_url,
                record.added_at,
                record.fetched_at,
            ],
        )?;
        Ok(())
    }

    /// Record a verified download. The sequence only ever goes up.
    pub(crate) fn updated(
        &self,
        id: &str,
        sequence: u64,
        title: &str,
        etag: Option<(&str, &str)>,
        cached_url: &str,
        now: i64,
    ) -> StoreResult<()> {
        let (etag_url, etag) = etag.unzip();
        self.db.execute(
            "UPDATE catalogs SET sequence = MAX(sequence, ?2), title = ?3, etag_url = ?4,
                etag = ?5, cached_url = ?6, fetched_at = ?7 WHERE id = ?1",
            params![
                id,
                i64::try_from(sequence)?,
                title,
                etag_url,
                etag,
                cached_url,
                now
            ],
        )?;
        Ok(())
    }

    /// Record a 304 answer: the cached copy is still current.
    pub(crate) fn checked(&self, id: &str, now: i64) -> StoreResult<()> {
        self.db.execute(
            "UPDATE catalogs SET fetched_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub(crate) fn remove(&self, id: &str) -> StoreResult<bool> {
        Ok(self
            .db
            .execute("DELETE FROM catalogs WHERE id = ?1", [id])?
            > 0)
    }
}

impl Store {
    /// The entries of My catalog, in the order they were saved.
    pub(crate) fn mine(&self) -> StoreResult<Vec<Entry>> {
        let mut statement = self
            .db
            .prepare("SELECT entry FROM mine ORDER BY position, id")?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
        let mut entries = Vec::new();
        for text in rows {
            entries.push(serde_json::from_str(&text?)?);
        }
        Ok(entries)
    }

    /// Save several entries at once, or none when one fails.
    pub(crate) fn put_mine_all(&mut self, entries: &[Entry], now: i64) -> StoreResult<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for entry in entries {
            tx.execute(
                "INSERT INTO mine (id, entry, position, updated_at)
                 VALUES (?1, ?2, (SELECT COALESCE(MAX(position), 0) + 1 FROM mine), ?3)
                 ON CONFLICT(id) DO UPDATE SET entry = excluded.entry,
                    updated_at = excluded.updated_at",
                params![entry.id(), serde_json::to_string(entry)?, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_mine(&self, id: &str) -> StoreResult<bool> {
        Ok(self.db.execute("DELETE FROM mine WHERE id = ?1", [id])? > 0)
    }

    /// The last change to My catalog, in Unix seconds.
    pub(crate) fn mine_updated(&self) -> StoreResult<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT MAX(updated_at) FROM mine", [], |r| r.get(0))?)
    }
}

const SELECT: &str = "SELECT id, source, kind, locations, title, trust, public_key, sequence,
    etag_url, etag, cached_url, added_at, fetched_at FROM catalogs";

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let invalid = |index, message: &str| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            message.to_owned().into(),
        )
    };
    let kind: String = row.get(2)?;
    let locations: String = row.get(3)?;
    let trust: String = row.get(5)?;
    let sequence: i64 = row.get(7)?;
    let etag_url: Option<String> = row.get(8)?;
    let etag: Option<String> = row.get(9)?;
    Ok(Record {
        id: row.get(0)?,
        source: row.get(1)?,
        kind: Kind::parse(&kind).ok_or_else(|| invalid(2, "unknown catalog kind"))?,
        locations: serde_json::from_str(&locations)
            .map_err(|_| invalid(3, "locations are not a JSON list"))?,
        title: row.get(4)?,
        trust: Trust::parse(&trust).ok_or_else(|| invalid(5, "unknown trust level"))?,
        public_key: row.get(6)?,
        sequence: u64::try_from(sequence).map_err(|_| invalid(7, "negative sequence"))?,
        etag: etag_url.zip(etag),
        cached_url: row.get(10)?,
        added_at: row.get(11)?,
        fetched_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn record(id: &str) -> Record {
        Record {
            id: id.into(),
            source: "gh:someone/catalog".into(),
            kind: Kind::Url,
            locations: vec!["https://example.org/catalog.json".into()],
            title: "Example".into(),
            trust: Trust::Signed,
            public_key: Some("RWQ...".into()),
            sequence: 7,
            etag: None,
            cached_url: None,
            added_at: 100,
            fetched_at: None,
        }
    }

    #[test]
    fn keeps_catalogs_and_raises_the_sequence_only() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store::open(profile.path()).unwrap();
        store.put(&record("a")).unwrap();
        store
            .updated(
                "a",
                9,
                "Example 2",
                Some(("https://example.org/catalog.json", "\"v9\"")),
                "https://example.org/catalog.json",
                200,
            )
            .unwrap();
        store
            .updated("a", 3, "Old", None, "https://example.org/catalog.json", 300)
            .unwrap();
        let saved = Store::open(profile.path())
            .unwrap()
            .get("a")
            .unwrap()
            .unwrap();
        assert_eq!(saved.sequence, 9);
        assert_eq!(saved.fetched_at, Some(300));
        assert_eq!(saved.public_key.as_deref(), Some("RWQ..."));
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.remove("a").unwrap());
        assert!(!store.remove("a").unwrap());
    }
}
