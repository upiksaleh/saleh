use std::ffi::OsString;
use std::fmt::{self, Write};
use std::path::{Path, PathBuf};

use clap::Subcommand;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use saleh_reader::{EditionKind, Reader, ReaderError, SurahId, VerseRef};
use serde::{Deserialize, Serialize};

use crate::editions::EditionSource;
use crate::profile::{StoreResult, create_directory, data_directory};
use crate::{EditionPaths, operation, render_read, verse_for_ayah};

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

#[derive(Clone, Serialize, Deserialize)]
struct SavedEdition {
    provider: String,
    id: String,
    revision: String,
    // OsString preserves paths with non-Unicode names on the local platform.
    directory: OsString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest_sha256: Option<String>,
}

type OpenReader = fn(&Path) -> Result<Reader, ReaderError>;

pub(crate) struct OpenedEdition {
    pub(crate) reader: Reader,
    citation: SavedEdition,
}

impl OpenedEdition {
    pub(crate) fn open(source: EditionSource, kind: EditionKind) -> StoreResult<Self> {
        let (directory, manifest_sha256, reader) = source.open_for_bookmark(kind)?;
        let edition = reader.edition();
        Ok(Self {
            citation: SavedEdition {
                provider: edition.provider.clone(),
                id: edition.id.clone(),
                revision: edition.revision.clone(),
                directory: directory.into_os_string(),
                manifest_sha256,
            },
            reader,
        })
    }
}

impl SavedEdition {
    fn reopen(&self, open: OpenReader, numbering: &str) -> StoreResult<OpenedEdition> {
        let directory = Path::new(&self.directory);
        let restore = || {
            if self.manifest_sha256.is_some() {
                format!("reinstall {self} to open this bookmark\nsaleh quran install DIR")
            } else {
                format!(
                    "restore {self} at {} to open this bookmark",
                    directory.display()
                )
            }
        };
        let reader = open(directory).map_err(|error| format!("{error}\n{}", restore()))?;
        let edition = reader.edition();
        if self.provider != edition.provider
            || self.id != edition.id
            || self.revision != edition.revision
            || numbering != edition.numbering.as_str()
            || self
                .manifest_sha256
                .as_deref()
                .is_some_and(|digest| digest != reader.manifest_sha256())
        {
            return Err(restore().into());
        }
        Ok(OpenedEdition {
            reader,
            citation: self.clone(),
        })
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
pub(crate) struct Bookmark {
    numbering: String,
    surah: u16,
    ayah: u16,
    arabic: SavedEdition,
    translation: Option<SavedEdition>,
}

pub(crate) struct BookmarkedVerse {
    pub(crate) reference: VerseRef,
    pub(crate) arabic: OpenedEdition,
    pub(crate) translation: Option<OpenedEdition>,
}

impl Bookmark {
    pub(crate) fn surah(&self) -> u16 {
        self.surah
    }

    pub(crate) fn address(&self) -> String {
        format!("{}:{}", self.surah, self.ayah)
    }

    fn reopen(&self) -> StoreResult<BookmarkedVerse> {
        let arabic = self.arabic.reopen(|p| Reader::open(p), &self.numbering)?;
        let translation = self
            .translation
            .as_ref()
            .map(|edition| edition.reopen(|p| Reader::open_translation(p), &self.numbering))
            .transpose()?;
        let surah = SurahId::try_from(self.surah)?;
        let reference = VerseRef::new(arabic.reader.edition().numbering, surah, self.ayah)?;
        arabic.reader.verse(reference)?;
        if let Some(edition) = &translation {
            edition.reader.verse(reference)?;
        }
        Ok(BookmarkedVerse {
            reference,
            arabic,
            translation,
        })
    }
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
    create_directory(database.parent().ok_or("missing data directory")?)?;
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

pub(crate) struct Bookmarks {
    database: PathBuf,
}

impl Bookmarks {
    pub(crate) fn new(profile: &Path) -> Self {
        Self {
            database: profile.join("bookmarks.sqlite3"),
        }
    }

    pub(crate) fn list(&self) -> StoreResult<Vec<(String, Bookmark)>> {
        let read = || -> StoreResult<_> {
            let mut bookmarks = Vec::new();
            if let Some(db) = existing_database(&self.database)? {
                let mut query = db.prepare("SELECT name, citation FROM bookmarks ORDER BY name")?;
                let mut rows = query.query([])?;
                while let Some(row) = rows.next()? {
                    let name: String = row.get(0)?;
                    let citation: String = row.get(1)?;
                    bookmarks.push((name, serde_json::from_str(&citation)?));
                }
            }
            Ok(bookmarks)
        };
        read().map_err(|error| self.with_path(error).into())
    }

    pub(crate) fn open(&self, name: &str) -> StoreResult<BookmarkedVerse> {
        let bookmark = load(&self.database, name).map_err(|error| self.with_path(error))?;
        bookmark
            .reopen()
            .map_err(|error| format!("Bookmark {name:?}: {bookmark}\n{error}").into())
    }

    pub(crate) fn save_verse(
        &self,
        name: &str,
        reference: VerseRef,
        arabic: &OpenedEdition,
        translation: Option<&OpenedEdition>,
    ) -> StoreResult<Bookmark> {
        let name = bookmark_name(name)?;
        arabic.reader.verse(reference)?;
        if let Some(edition) = translation {
            edition
                .reader
                .verse(reference)
                .map_err(|error| format!("cannot save translation: {error}"))?;
        }
        let bookmark = Bookmark {
            numbering: reference.numbering().as_str().into(),
            surah: u16::from(reference.surah().number()),
            ayah: reference.ayah(),
            arabic: arabic.citation.clone(),
            translation: translation.map(|edition| edition.citation.clone()),
        };
        save(&self.database, &name, &bookmark).map_err(|error| self.with_path(error))?;
        Ok(bookmark)
    }

    fn with_path(&self, error: impl fmt::Display) -> String {
        format!("{}: {error}", self.database.display())
    }
}

pub(crate) fn run(command: BookmarkCommand) -> Result<Vec<u8>, (u8, String)> {
    let bookmarks = Bookmarks::new(&data_directory().map_err(operation)?);
    match command {
        BookmarkCommand::Add {
            name,
            surah,
            ayah,
            paths,
        } => {
            let id = SurahId::try_from(surah).map_err(|e| (2, e.to_string()))?;
            let (arabic, translation) = paths.resolve().map_err(operation)?;
            let arabic = OpenedEdition::open(arabic, EditionKind::ArabicText).map_err(operation)?;
            let reference = verse_for_ayah(&arabic.reader, id, ayah)?.reference();
            let translation = translation
                .map(|source| OpenedEdition::open(source, EditionKind::Translation))
                .transpose()
                .map_err(|e| operation(format!("cannot save translation: {e}")))?;
            let bookmark = bookmarks
                .save_verse(&name, reference, &arabic, translation.as_ref())
                .map_err(operation)?;
            Ok(format!("Saved {name}: {bookmark}\n").into_bytes())
        }
        BookmarkCommand::Open { name, json } => {
            let BookmarkedVerse {
                reference,
                arabic,
                translation,
            } = bookmarks.open(&name).map_err(operation)?;
            let verse = arabic.reader.verse(reference).map_err(operation)?;
            render_read(
                reference.surah(),
                arabic.reader.edition(),
                std::slice::from_ref(verse),
                translation.as_ref().map(|edition| &edition.reader),
                json,
            )
        }
        BookmarkCommand::List => {
            let mut output = String::new();
            for (name, bookmark) in bookmarks.list().map_err(operation)? {
                writeln!(output, "{name}\t{bookmark}").map_err(operation)?;
            }
            Ok(output.into_bytes())
        }
    }
}
