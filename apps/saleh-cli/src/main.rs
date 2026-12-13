mod audio_library;
mod bookmarks;
mod catalog;
mod catalogs;
mod download;
mod editions;
mod playback;
mod profile;
mod tui;

#[cfg(all(test, unix))]
mod fixture_tests;

use std::fmt;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, ColorChoice, CommandFactory, Parser, Subcommand};
use saleh_reader::{Edition, EditionKind, Reader, SurahId, Verse, VerseRef};
use serde_json::json;

use editions::{EditionSource, Library};
use profile::StoreResult;

#[derive(Parser)]
#[command(name = "saleh", version, color = ColorChoice::Never)]
struct Options {
    /// Use only local data.
    #[arg(long, global = true)]
    offline: bool,
    /// Language of the interactive interface and catalog names [default: en, or the saved choice].
    #[arg(long, value_enum, global = true)]
    lang: Option<tui::Language>,
    /// Let the terminal handle bidirectional text and Arabic shaping.
    #[arg(long)]
    terminal_bidi: bool,
    /// Disable mouse capture in the interactive interface.
    #[arg(long)]
    no_mouse: bool,
    /// Use a built-in theme or a TOML theme file in the interactive interface.
    #[arg(long, value_name = "NAME_OR_FILE")]
    theme: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show the active profile and audio backend availability.
    Doctor,
    /// Save and reopen a verse with its selected editions.
    Bookmark {
        #[command(subcommand)]
        command: bookmarks::BookmarkCommand,
    },
    /// Add, browse and play catalogs: shared collections of recitations, recordings and verse lists.
    Catalog {
        #[command(subcommand)]
        command: catalogs::cli::CatalogCommand,
    },
    /// Read or listen to a surah.
    Quran {
        #[command(subcommand)]
        command: QuranCommand,
    },
}

#[derive(Subcommand)]
enum QuranCommand {
    /// Search MP3Quran reciters by name and list their permanent codes.
    Reciters {
        query: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List MP3Quran sets for a reciter code, with style, riwayah and coverage.
    Recitations {
        reciter: String,
        /// Show only sets covering this surah.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=114))]
        surah: Option<u16>,
        #[arg(long)]
        json: bool,
    },
    /// Download and select one MP3Quran recording for offline playback.
    Download {
        surah: u16,
        #[arg(long, value_name = "SET")]
        recitation: String,
    },
    /// List downloaded recording revisions and their installation IDs.
    Recordings,
    /// Play a local recording or stream a selected MP3Quran set. Enter pause, resume, seek MS, position, or quit.
    Play {
        surah: u16,
        /// Stream this MP3Quran recitation (e.g. mahmoud-husary/r1).
        #[arg(long, value_name = "SET")]
        stream: Option<String>,
        /// Play a specific downloaded revision from quran recordings.
        #[arg(long, conflicts_with = "stream", value_parser = clap::value_parser!(i64).range(1..))]
        installation: Option<i64>,
        /// Start from the beginning instead of the saved listening position.
        #[arg(long)]
        from_start: bool,
        /// Select an mpv audio output (use null for silent playback).
        #[arg(long, value_name = "DRIVER")]
        ao: Option<String>,
    },
    /// Read a surah or an individual ayah from a local edition.
    Read(ReadOptions),
    /// Copy an edition package into the profile and select it for offline reading.
    Install {
        #[arg(value_name = "DIR")]
        directory: PathBuf,
    },
    /// List installed editions and their installation IDs.
    Editions,
    /// Select an installed Arabic edition or translation.
    Use {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        installation_id: i64,
    },
}

#[derive(Args)]
struct EditionPaths {
    /// Read from this directory instead of the active Arabic edition.
    #[arg(long, value_name = "DIR")]
    edition: Option<PathBuf>,
    /// Read the translation from this directory.
    #[arg(long, value_name = "DIR")]
    translation: Option<PathBuf>,
    /// Read without the active translation.
    #[arg(long, conflicts_with = "translation")]
    no_translation: bool,
}

impl EditionPaths {
    fn resolve(self) -> StoreResult<(EditionSource, Option<EditionSource>)> {
        let translation = self.translation.map(EditionSource::Directory);
        if let Some(edition) = self.edition {
            return Ok((EditionSource::Directory(edition), translation));
        }
        let library = Library::for_current_profile()?;
        let include_translation = translation.is_none() && !self.no_translation;
        let (arabic, installed_translation) = library.active_sources(include_translation)?;
        Ok((arabic, translation.or(installed_translation)))
    }
}

#[derive(Args)]
struct ReadOptions {
    surah: u16,
    #[command(flatten)]
    paths: EditionPaths,
    /// Return just this ayah.
    #[arg(long)]
    ayah: Option<u16>,
    /// Emit a versioned JSON document.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    run(Options::parse())
}

fn run(options: Options) -> ExitCode {
    let result = match options.command {
        Some(Command::Doctor) => playback::doctor().map_err(operation),
        Some(Command::Quran { command }) => quran(
            command,
            options.offline,
            options.lang.unwrap_or(tui::Language::En),
        ),
        Some(Command::Bookmark { command }) => bookmarks::run(command),
        Some(Command::Catalog { command }) => catalogs::cli::run(
            command,
            options.offline,
            options.lang.unwrap_or(tui::Language::En),
        ),
        None if io::stdin().is_terminal() && io::stdout().is_terminal() => {
            return match tui::run(
                options.lang,
                options.terminal_bidi,
                options.offline,
                !options.no_mouse,
                options.theme.as_deref(),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
        None => return finish_output(Options::command().print_help()),
    };
    match result {
        Ok(output) => finish_output(io::stdout().lock().write_all(&output)),
        Err((status, message)) => {
            eprintln!("{message}");
            ExitCode::from(status)
        }
    }
}

fn quran(
    command: QuranCommand,
    offline: bool,
    language: tui::Language,
) -> Result<Vec<u8>, (u8, String)> {
    let online = || catalog::online(offline, language).map_err(operation);
    match command {
        QuranCommand::Reciters { query, json } => {
            catalog::reciters(&online()?, query.as_deref(), json).map_err(operation)
        }
        QuranCommand::Recitations {
            reciter,
            surah,
            json,
        } => {
            let surah = surah
                .map(SurahId::try_from)
                .transpose()
                .map_err(|e| (2, e.to_string()))?;
            catalog::recitations(&online()?, &reciter, surah, json).map_err(operation)
        }
        QuranCommand::Recordings => {
            audio_library::AudioLibrary::open(&profile::data_directory().map_err(operation)?)
                .and_then(|db| db.list())
                .map_err(operation)
        }
        QuranCommand::Download { surah, recitation } => {
            let surah = SurahId::try_from(surah).map_err(|e| (2, e.to_string()))?;
            download::run(online()?, &recitation, surah).map_err(operation)
        }
        QuranCommand::Play {
            surah,
            ao,
            stream,
            installation,
            from_start,
        } => {
            let surah = SurahId::try_from(surah).map_err(|error| (2, error.to_string()))?;
            if let Some(code) = stream {
                let recording = online()?.resolve(&code, surah).map_err(operation)?;
                playback::stream(recording, ao.as_deref(), from_start).map_err(operation)?;
            } else {
                playback::play(surah, ao.as_deref(), installation, from_start)
                    .map_err(operation)?;
            }
            Ok(Vec::new())
        }
        QuranCommand::Read(options) => read(options),
        QuranCommand::Install { directory } => {
            let library = Library::for_current_profile().map_err(operation)?;
            let edition = library.install(&directory).map_err(|error| {
                operation(format!(
                    "cannot install edition from {}: {error}",
                    directory.display()
                ))
            })?;
            Ok(format!("Available offline\n{edition}\n").into_bytes())
        }
        QuranCommand::Editions => Library::for_current_profile()
            .and_then(|library| library.list())
            .map_err(operation),
        QuranCommand::Use { installation_id } => {
            let edition = Library::for_current_profile()
                .and_then(|library| library.select(installation_id))
                .map_err(operation)?;
            Ok(format!("Selected edition\n{edition}\n").into_bytes())
        }
    }
}

fn read(options: ReadOptions) -> Result<Vec<u8>, (u8, String)> {
    let surah = SurahId::try_from(options.surah).map_err(|error| (2, error.to_string()))?;
    let (arabic, translation) = options.paths.resolve().map_err(operation)?;
    let reader = arabic.open(EditionKind::ArabicText).map_err(operation)?;
    let verses = if let Some(ayah) = options.ayah {
        std::slice::from_ref(verse_for_ayah(&reader, surah, ayah)?)
    } else {
        reader
            .surah(surah)
            .map_err(|error| (1, error.to_string()))?
            .verses()
    };
    let translation = translation
        .map(|source| source.open(EditionKind::Translation))
        .transpose()
        .map_err(|error| (1, format!("cannot read translation: {error}")))?;
    render_read(
        surah,
        reader.edition(),
        verses,
        translation.as_ref(),
        options.json,
    )
}

fn verse_for_ayah(reader: &Reader, surah: SurahId, ayah: u16) -> Result<&Verse, (u8, String)> {
    let reference = VerseRef::new(reader.edition().numbering, surah, ayah)
        .map_err(|error| (2, error.to_string()))?;
    reader
        .verse(reference)
        .map_err(|error| (1, error.to_string()))
}

fn render_read(
    surah: SurahId,
    edition: &Edition,
    verses: &[Verse],
    translation: Option<&Reader>,
    json: bool,
) -> Result<Vec<u8>, (u8, String)> {
    let mut rows = Vec::with_capacity(verses.len());
    for verse in verses {
        let translated = translation
            .map(|reader| reader.verse(verse.reference()))
            .transpose()
            .map_err(|error| (1, format!("cannot read translation: {error}")))?;
        rows.push(ReadVerse {
            arabic: verse,
            translation: translated,
        });
    }

    if json {
        let document = render_json(surah, edition, &rows, translation);
        let mut output = serde_json::to_vec(&document).map_err(|error| (1, error.to_string()))?;
        output.push(b'\n');
        Ok(output)
    } else {
        let mut text = String::new();
        for row in rows {
            text.push_str(row.arabic.text());
            text.push('\n');
            if let Some(translated) = row.translation {
                text.push_str(translated.text());
                text.push('\n');
                if let Some(notes) = translated.footnotes() {
                    text.push_str(notes);
                    text.push('\n');
                }
            }
        }
        let attribution = &edition.attribution;
        text.push_str(&format!(
            "\n{} ({})\n{}\n",
            attribution.publisher, attribution.source_url, attribution.notice
        ));
        if let Some(reader) = translation {
            let ed = reader.edition();
            text.push_str(&format!(
                "\nTranslation: {}/{} ({}, revision {})\n{}\n{} ({})\n{}\n",
                ed.provider,
                ed.id,
                ed.language,
                ed.revision,
                reader.translator().unwrap_or_default(),
                ed.attribution.publisher,
                ed.attribution.source_url,
                ed.attribution.notice
            ));
        }
        Ok(text.into_bytes())
    }
}

struct ReadVerse<'a> {
    arabic: &'a Verse,
    translation: Option<&'a Verse>,
}

fn render_json(
    surah: SurahId,
    edition: &Edition,
    verses: &[ReadVerse],
    translation: Option<&Reader>,
) -> serde_json::Value {
    let verses: Vec<_> = verses
        .iter()
        .map(|row| {
            let mut verse =
                json!({ "ayah": row.arabic.reference().ayah(), "text": row.arabic.text() });
            if let Some(translated) = row.translation {
                verse["translation"] = json!(translated.text());
                if let Some(notes) = translated.footnotes() {
                    verse["translation_footnotes"] = json!(notes);
                }
            }
            verse
        })
        .collect();
    let mut document = json!({
        "schema_version": 1,
        "numbering": edition.numbering.as_str(),
        "provider": edition.provider,
        "edition_id": edition.id,
        "revision": edition.revision,
        "attribution": edition.attribution,
        "surah": surah.number(),
        "verses": verses,
    });
    if let Some(reader) = translation {
        let edition = reader.edition();
        document["translation"] = json!({
            "provider": edition.provider,
            "edition_id": edition.id,
            "revision": edition.revision,
            "language": edition.language,
            "translator": reader.translator(),
            "attribution": edition.attribution,
        });
    }
    document
}

fn operation(error: impl fmt::Display) -> (u8, String) {
    (1, error.to_string())
}

fn finish_output(result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cannot write output: {error}");
            ExitCode::FAILURE
        }
    }
}
