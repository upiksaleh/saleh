mod bookmarks;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, ColorChoice, CommandFactory, Parser, Subcommand};
use saleh_reader::{Edition, Reader, SurahId, Verse, VerseRef};
use serde_json::json;

#[derive(Parser)]
#[command(name = "saleh", version, color = ColorChoice::Never)]
struct Options {
    /// Use only local data.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Save and reopen a verse with its selected editions.
    Bookmark {
        #[command(subcommand)]
        command: bookmarks::BookmarkCommand,
    },
    /// Read Quran text.
    Quran {
        #[command(subcommand)]
        command: QuranCommand,
    },
}

#[derive(Subcommand)]
enum QuranCommand {
    /// Read a surah or an individual ayah from a local edition.
    Read(ReadOptions),
}

#[derive(Args)]
struct EditionPaths {
    /// Directory containing the Arabic edition manifest and verses.
    #[arg(long)]
    edition: PathBuf,
    /// Include the translation from this local edition directory.
    #[arg(long, value_name = "DIR")]
    translation: Option<PathBuf>,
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
    let result = match Options::parse().command {
        Some(Command::Quran {
            command: QuranCommand::Read(options),
        }) => read(options),
        Some(Command::Bookmark { command }) => bookmarks::run(command),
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

fn read(options: ReadOptions) -> Result<Vec<u8>, (u8, String)> {
    let surah = SurahId::try_from(options.surah).map_err(|error| (2, error.to_string()))?;
    let reader = Reader::open(options.paths.edition).map_err(|error| (1, error.to_string()))?;
    let verses = if let Some(ayah) = options.ayah {
        std::slice::from_ref(verse_for_ayah(&reader, surah, ayah)?)
    } else {
        reader
            .surah(surah)
            .map_err(|error| (1, error.to_string()))?
            .verses()
    };
    let translation = options
        .paths
        .translation
        .map(Reader::open_translation)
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
            translation: translated.map(Verse::text),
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
                text.push_str(translated);
                text.push('\n');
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
    translation: Option<&'a str>,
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
            if let Some(text) = row.translation {
                verse["translation"] = json!(text);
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
