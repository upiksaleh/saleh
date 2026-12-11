use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use directories::ProjectDirs;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use saleh_reader::{Reader, ReaderError, SurahId};
use serde::{Deserialize, Serialize};

use crate::{EditionPaths, render_read, verse_for_ayah};

type StoreResult<T> = Result<T, Box<dyn Error>>;

#[derive(Subcommand)]
pub(crate) enum BookmarkCommand {
    /// Save a verse under a new name.
    Add {
        #[arg(value_parser = bookmark_name)]
        name: String,
        surah: u16,
        #[arg(long)]
        ayah: u16,
        #[command(flatten)]
        paths: EditionPaths,
    },
    /// Read a saved verse from its original editions.
    Open {
        #[arg(value_parser = bookmark_name)]
        name: String,
        /// Emit the same JSON document as quran read.
        #[arg(long)]
        json: bool,
    },
    /// Show saved names and citations.
    List,
}

fn bookmark_name(value: &str) -> Result<String, String> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err("use a nonempty bookmark name without control characters".into());
    }
    Ok(value.to_owned())
}

#[derive(Serialize, Deserialize)]
struct SavedEdition {
    provider: String,
    id: String,
    revision: String,
    // OsString preserves paths with non-Unicode names on the local platform.
    directory: OsString,
}

type OpenReader = fn(&Path) -> Result<Reader, ReaderError>;

impl SavedEdition {
    fn capture(path: &Path, open: OpenReader) -> StoreResult<(Self, Reader)> {
        let directory = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let reader = open(&directory)?;
        let edition = reader.edition();
        Ok((
            Self {
                provider: edition.provider.clone(),
                id: edition.id.clone(),
                revision: edition.revision.clone(),
                directory: directory.into_os_string(),
            },
            reader,
        ))
    }

    fn reopen(&self, open: OpenReader, numbering: &str) -> StoreResult<Reader> {
        let directory = Path::new(&self.directory);
        let reader = open(directory)?;
        let edition = reader.edition();
        if self.provider != edition.provider
            || self.id != edition.id
            || self.revision != edition.revision
            || numbering != edition.numbering.as_str()
        {
            return Err(format!(
                "restore {self} at {} to open this bookmark",
                directory.display()
            )
            .into());
        }
        Ok(reader)
    }
}

impl fmt::Display for SavedEdition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{} (revision {})",
            self.provider, self.id, self.revision
        )
    }
}

#[derive(Serialize, Deserialize)]
struct Bookmark {
    numbering: String,
    surah: u16,
    ayah: u16,
    arabic: SavedEdition,
    translation: Option<SavedEdition>,
}

impl fmt::Display for Bookmark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}:{} · {}",
            self.numbering, self.surah, self.ayah, self.arabic
        )?;
        if let Some(edition) = &self.translation {
            write!(f, " · {edition}")?;
        }
        Ok(())
    }
}

fn data_directory() -> StoreResult<PathBuf> {
    if let Some(path) = std::env::var_os("SALEH_DATA_DIR") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("SALEH_DATA_DIR must be an absolute path".into());
        }
        return Ok(path);
    }
    let dirs =
        ProjectDirs::from("", "", "Saleh").ok_or("cannot locate the user's data directory")?;
    Ok(dirs.data_local_dir().to_owned())
}

fn schema_version(connection: &Connection) -> StoreResult<u32> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

fn check_version(version: u32) -> StoreResult<()> {
    if version != 1 {
        return Err(format!("unsupported bookmark database version {version}").into());
    }
    Ok(())
}

fn save(database: &Path, name: &str, bookmark: &Bookmark) -> StoreResult<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(database.parent().ok_or("missing data directory")?)?;
    let mut connection = Connection::open(database)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match schema_version(&tx)? {
        0 => {
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                r.get::<_, bool>(0)
            })? {
                return Err("unrecognized bookmark database".into());
            }
            tx.execute_batch(
                "CREATE TABLE bookmarks (name TEXT PRIMARY KEY NOT NULL, citation TEXT NOT NULL);
                              PRAGMA user_version = 1;",
            )?;
        }
        version => check_version(version)?,
    }
    let inserted = tx.execute(
        "INSERT INTO bookmarks (name, citation) VALUES (?1, ?2) ON CONFLICT(name) DO NOTHING",
        params![name, serde_json::to_string(bookmark)?],
    )?;
    if inserted == 0 {
        return Err(format!("bookmark {name:?} already exists").into());
    }
    Ok(tx.commit()?)
}

fn existing_database(path: &Path) -> StoreResult<Option<Connection>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    check_version(schema_version(&connection)?)?;
    Ok(Some(connection))
}

fn load(database: &Path, name: &str) -> StoreResult<Bookmark> {
    let missing = || format!("bookmark {name:?} does not exist");
    let db = existing_database(database)?.ok_or_else(missing)?;
    let value: String = db
        .query_row(
            "SELECT citation FROM bookmarks WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(missing)?;
    Ok(serde_json::from_str(&value)?)
}

fn list(database: &Path) -> StoreResult<Vec<u8>> {
    use std::fmt::Write;
    let mut output = String::new();
    if let Some(db) = existing_database(database)? {
        let mut query = db.prepare("SELECT name, citation FROM bookmarks ORDER BY name")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let citation: String = row.get(1)?;
            let bookmark: Bookmark = serde_json::from_str(&citation)?;
            writeln!(output, "{name}\t{bookmark}")?;
        }
    }
    Ok(output.into_bytes())
}

fn operation(error: impl fmt::Display) -> (u8, String) {
    (1, error.to_string())
}

pub(crate) fn run(command: BookmarkCommand) -> Result<Vec<u8>, (u8, String)> {
    let database = data_directory()
        .map_err(operation)?
        .join("bookmarks.sqlite3");
    let db_error = |e| operation(format!("{}: {e}", database.display()));
    match command {
        BookmarkCommand::Add {
            name,
            surah,
            ayah,
            paths,
        } => {
            let id = SurahId::try_from(surah).map_err(|e| (2, e.to_string()))?;
            let (arabic, reader) =
                SavedEdition::capture(&paths.edition, |p| Reader::open(p)).map_err(operation)?;
            let reference = verse_for_ayah(&reader, id, ayah)?.reference();
            let translation = paths
                .translation
                .map(|path| -> StoreResult<_> {
                    let (saved, reader) =
                        SavedEdition::capture(&path, |p| Reader::open_translation(p))?;
                    reader.verse(reference)?;
                    Ok(saved)
                })
                .transpose()
                .map_err(|e| operation(format!("cannot save translation: {e}")))?;
            let bookmark = Bookmark {
                numbering: reference.numbering().as_str().into(),
                surah,
                ayah,
                arabic,
                translation,
            };
            save(&database, &name, &bookmark).map_err(db_error)?;
            Ok(format!("Saved {name}: {bookmark}\n").into_bytes())
        }
        BookmarkCommand::Open { name, json } => {
            let saved = load(&database, &name).map_err(db_error)?;
            let unavailable = |e| operation(format!("Bookmark {name:?}: {saved}\n{e}"));
            let arabic = saved
                .arabic
                .reopen(|p| Reader::open(p), &saved.numbering)
                .map_err(unavailable)?;
            let translation = saved
                .translation
                .as_ref()
                .map(|edition| edition.reopen(|p| Reader::open_translation(p), &saved.numbering))
                .transpose()
                .map_err(unavailable)?;
            let surah = SurahId::try_from(saved.surah).map_err(|e| unavailable(e.into()))?;
            let verse = verse_for_ayah(&arabic, surah, saved.ayah)
                .map_err(|(_, message)| unavailable(message.into()))?;
            render_read(
                surah,
                arabic.edition(),
                std::slice::from_ref(verse),
                translation.as_ref(),
                json,
            )
            .map_err(|(_, message)| unavailable(message.into()))
        }
        BookmarkCommand::List => list(&database).map_err(db_error),
    }
}
