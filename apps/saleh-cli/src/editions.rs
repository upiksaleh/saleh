use std::fmt::{self, Write};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use fs4::FileExt;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior, params};
use saleh_reader::{EditionKind, Reader, ReaderError};

use crate::profile::{StoreResult, create_directory, data_directory};

const PACKAGE_FILES: [&str; 2] = ["manifest.json", "verses.json"];
const SELECT_INSTALLATIONS: &str = "SELECT installation_id, digest, kind, provider, edition_id,
    revision, language, first_surah, last_surah, active FROM installed_editions";

pub(crate) enum EditionSource {
    Directory(PathBuf),
    Installed(Installation),
}

impl EditionSource {
    pub(crate) fn open(&self, kind: EditionKind) -> StoreResult<Reader> {
        match self {
            Self::Directory(path) => Ok(match kind {
                EditionKind::ArabicText => Reader::open(path)?,
                EditionKind::Translation => Reader::open_translation(path)?,
            }),
            Self::Installed(edition) => edition.open(),
        }
    }

    pub(crate) fn open_for_bookmark(
        mut self,
        kind: EditionKind,
    ) -> StoreResult<(PathBuf, Option<String>, Reader)> {
        if let Self::Directory(path) = &mut self {
            *path = path
                .canonicalize()
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        let reader = self.open(kind)?;
        let (directory, digest) = match self {
            Self::Directory(path) => (path, None),
            Self::Installed(edition) => (edition.directory, Some(edition.digest)),
        };
        Ok((directory, digest, reader))
    }
}

pub(crate) struct Installation {
    pub(crate) installation_id: i64,
    digest: String,
    pub(crate) kind: EditionKind,
    pub(crate) provider: String,
    pub(crate) edition_id: String,
    pub(crate) revision: String,
    pub(crate) language: String,
    pub(crate) first_surah: u8,
    pub(crate) last_surah: u8,
    pub(crate) active: bool,
    pub(crate) directory: PathBuf,
}

impl Installation {
    fn from_row(row: &Row<'_>, root: &Path) -> rusqlite::Result<Self> {
        let digest: String = row.get(1)?;
        let directory = root.join(&digest);
        let kind: String = row.get(2)?;
        let kind = match kind.as_str() {
            "arabic_text" => EditionKind::ArabicText,
            "translation" => EditionKind::Translation,
            _ => {
                let error = io::Error::new(io::ErrorKind::InvalidData, "invalid edition kind");
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    error.into(),
                ));
            }
        };
        Ok(Self {
            installation_id: row.get(0)?,
            digest,
            kind,
            provider: row.get(3)?,
            edition_id: row.get(4)?,
            revision: row.get(5)?,
            language: row.get(6)?,
            first_surah: row.get(7)?,
            last_surah: row.get(8)?,
            active: row.get(9)?,
            directory,
        })
    }

    fn open(&self) -> StoreResult<Reader> {
        let unavailable = |reason: &dyn fmt::Display| {
            format!(
                "cannot open {}/{} (revision {}) at {}: {reason}\nReinstall this edition with `saleh quran install DIR`.",
                self.provider,
                self.edition_id,
                self.revision,
                self.directory.display(),
            )
        };
        let reader = Reader::open_package(&self.directory).map_err(|error| unavailable(&error))?;
        if self.digest != reader.manifest_sha256() || self.kind != reader.kind() {
            return Err(unavailable(&"package does not match the registered edition").into());
        }
        Ok(reader)
    }

    pub(crate) fn has_files(&self) -> bool {
        PACKAGE_FILES
            .iter()
            .all(|name| self.directory.join(name).is_file())
    }
}

impl fmt::Display for Installation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let selection = if self.active { "active" } else { "installed" };
        let kind = match self.kind {
            EditionKind::ArabicText => "Arabic text",
            EditionKind::Translation => "Translation",
        };
        write!(
            f,
            "{}\t{selection}\t{kind} ({})\t{}/{} (revision {})\tsurahs {}–{}\t{}",
            self.installation_id,
            self.language,
            self.provider,
            self.edition_id,
            self.revision,
            self.first_surah,
            self.last_surah,
            self.directory.display(),
        )
    }
}

pub(crate) struct Library {
    profile: PathBuf,
    root: PathBuf,
}

impl Library {
    pub(crate) fn for_current_profile() -> StoreResult<Self> {
        Ok(Self::new(data_directory()?))
    }

    pub(crate) fn new(profile: PathBuf) -> Self {
        let root = profile.join("editions");
        Self { profile, root }
    }

    fn database(&self) -> PathBuf {
        self.profile.join("editions.sqlite3")
    }

    fn lock(&self) -> StoreResult<File> {
        create_directory(&self.profile)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.profile.join("editions.lock"))?;
        FileExt::lock(&lock)?;
        Ok(lock)
    }

    fn read_database(&self) -> StoreResult<Option<Connection>> {
        let database = self.database();
        if !database.try_exists()? {
            return Ok(None);
        }
        // SQLite may need to roll back a hot journal even for a read command.
        let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        match schema_version(&db)? {
            0 => Ok(None),
            1 => Ok(Some(db)),
            version => Err(format!("unsupported edition database version {version}").into()),
        }
    }

    fn write_database(&self) -> StoreResult<Connection> {
        let db = Connection::open(self.database())?;
        db.pragma_update(None, "synchronous", "FULL")?;
        Ok(db)
    }

    pub(crate) fn installations(&self, active_only: bool) -> StoreResult<Vec<Installation>> {
        let Some(db) = self.read_database()? else {
            return Ok(Vec::new());
        };
        let mut query = db.prepare(&format!(
            "{SELECT_INSTALLATIONS} WHERE NOT ?1 OR active ORDER BY installation_id"
        ))?;
        let listed = query
            .query_map([active_only], |row| Installation::from_row(row, &self.root))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(listed)
    }

    fn find(&self, db: &Connection, id: i64) -> StoreResult<Installation> {
        db.query_row(
            &format!("{SELECT_INSTALLATIONS} WHERE installation_id = ?1"),
            [id],
            |row| Installation::from_row(row, &self.root),
        )
        .optional()?
        .ok_or_else(|| {
            format!("installation {id} does not exist; run `saleh quran editions`").into()
        })
    }

    pub(crate) fn active_sources(
        &self,
        include_translation: bool,
    ) -> StoreResult<(EditionSource, Option<EditionSource>)> {
        let mut arabic = None;
        let mut translation = None;
        for edition in self.installations(true)? {
            if edition.kind == EditionKind::ArabicText {
                arabic = Some(EditionSource::Installed(edition));
            } else if include_translation {
                translation = Some(EditionSource::Installed(edition));
            }
        }
        let arabic = arabic.ok_or(
            "no Arabic edition is installed; use `saleh quran install DIR` or pass `--edition DIR`",
        )?;
        Ok((arabic, translation))
    }

    pub(crate) fn list(&self) -> StoreResult<Vec<u8>> {
        let editions = self.installations(false)?;
        if editions.is_empty() {
            return Ok(b"No editions installed. Use `saleh quran install DIR` to install a local edition.\n".to_vec());
        }
        let mut output = String::new();
        for edition in editions {
            write!(output, "{edition}")?;
            if !edition.has_files() {
                output.push_str("\treinstall required");
            }
            output.push('\n');
        }
        Ok(output.into_bytes())
    }

    pub(crate) fn select(&self, id: i64) -> StoreResult<Installation> {
        let _lock = self.lock()?;
        let db = self.read_database()?.ok_or("no editions are installed")?;
        let mut edition = self.find(&db, id)?;
        edition.open()?;
        let mut db = self.write_database()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        activate(&tx, id)?;
        tx.commit()?;
        edition.active = true;
        Ok(edition)
    }

    pub(crate) fn clear_translation(&self) -> StoreResult<()> {
        let _lock = self.lock()?;
        if let Some(db) = self.read_database()? {
            db.pragma_update(None, "synchronous", "FULL")?;
            db.execute(
                "UPDATE installed_editions SET active = 0 WHERE kind = 'translation' AND active",
                [],
            )?;
        }
        Ok(())
    }

    pub(crate) fn install(&self, source: &Path) -> StoreResult<Installation> {
        let _lock = self.lock()?;
        drop(self.read_database()?);
        let reader = Reader::open_package(source)?;
        let digest = reader.manifest_sha256();
        let destination = self.root.join(digest);
        let staging_root = self.root.join(".staging");
        clear_staging(&staging_root)?;

        if !reusable(&destination, digest)? {
            create_directory(&staging_root)?;
            let staging = tempfile::tempdir_in(&staging_root)?;
            let package = staging.path().join("package");
            fs::create_dir(&package)?;
            for name in PACKAGE_FILES {
                copy_and_sync(&source.join(name), &package.join(name))?;
            }
            let copied = Reader::open_package(&package)?;
            if copied.manifest_sha256() != digest {
                return Err("the source edition changed during installation; try again".into());
            }
            sync_directory(&package)?;
            // Keep a damaged copy out of the way while restoring this exact package.
            match fs::symlink_metadata(&destination) {
                Ok(_) => fs::rename(&destination, staging.path().join("previous"))?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error.into()),
            }
            fs::rename(&package, &destination)?;
            sync_directory(staging.path())?;
        }
        sync_directory(&self.root)?;
        sync_directory(&self.profile)?;
        self.register(&reader)
    }

    fn register(&self, reader: &Reader) -> StoreResult<Installation> {
        let mut db = self.write_database()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_schema(&tx)?;
        let edition = reader.edition();
        let coverage = reader.coverage();
        tx.execute(
            "INSERT INTO installed_editions
                (digest, kind, provider, edition_id, revision, language, first_surah, last_surah)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(digest) DO NOTHING",
            params![
                reader.manifest_sha256(),
                reader.kind().as_str(),
                edition.provider,
                edition.id,
                edition.revision,
                edition.language,
                coverage.start().number(),
                coverage.end().number(),
            ],
        )?;
        let id = tx.query_row(
            "SELECT installation_id FROM installed_editions WHERE digest = ?1",
            [reader.manifest_sha256()],
            |row| row.get(0),
        )?;
        activate(&tx, id)?;
        let installed = self.find(&tx, id)?;
        tx.commit()?;
        Ok(installed)
    }
}

fn schema_version(db: &Connection) -> rusqlite::Result<i64> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn ensure_schema(db: &Connection) -> StoreResult<()> {
    match schema_version(db)? {
        0 => {
            if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |row| {
                row.get::<_, bool>(0)
            })? {
                return Err("unrecognized edition database".into());
            }
            db.execute_batch(
                "CREATE TABLE installed_editions (
                    installation_id INTEGER PRIMARY KEY,
                    digest TEXT NOT NULL UNIQUE CHECK(length(digest) = 64 AND digest NOT GLOB '*[^0-9a-f]*'),
                    kind TEXT NOT NULL CHECK(kind IN ('arabic_text', 'translation')),
                    provider TEXT NOT NULL,
                    edition_id TEXT NOT NULL,
                    revision TEXT NOT NULL,
                    language TEXT NOT NULL,
                    first_surah INTEGER NOT NULL,
                    last_surah INTEGER NOT NULL,
                    active INTEGER NOT NULL DEFAULT 0 CHECK(active IN (0, 1))
                 );
                 CREATE UNIQUE INDEX one_active_edition_per_kind ON installed_editions(kind) WHERE active;
                 PRAGMA user_version = 1;",
            )?;
        }
        1 => (),
        version => return Err(format!("unsupported edition database version {version}").into()),
    }
    Ok(())
}

fn activate(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE installed_editions SET active = 0
         WHERE active AND installation_id <> ?1
           AND kind = (SELECT kind FROM installed_editions WHERE installation_id = ?1)",
        [id],
    )?;
    db.execute(
        "UPDATE installed_editions SET active = 1 WHERE installation_id = ?1 AND NOT active",
        [id],
    )?;
    Ok(())
}

fn reusable(directory: &Path, digest: &str) -> StoreResult<bool> {
    match Reader::open_package(directory) {
        Ok(reader) => Ok(reader.manifest_sha256() == digest),
        Err(ReaderError::Open { path, source })
            if !matches!(
                source.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::NotADirectory
                    | io::ErrorKind::InvalidInput
            ) =>
        {
            Err(ReaderError::Open { path, source }.into())
        }
        Err(_) => Ok(false),
    }
}

fn clear_staging(directory: &Path) -> io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn copy_and_sync(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected a regular file at {}", source.display()),
        ));
    }
    let mut input = File::open(source)?;
    let mut output = File::create_new(destination)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()
}

fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    // Opening a directory with File::open is supported on Unix.
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
