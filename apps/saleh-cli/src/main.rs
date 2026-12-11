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
struct ReadOptions {
    surah: u16,
    /// Directory containing the Arabic edition manifest and verses.
    #[arg(long)]
    edition: PathBuf,
    /// Include the translation from this local edition directory.
    #[arg(long, value_name = "DIR")]
    translation: Option<PathBuf>,
    /// Return just this ayah.
    #[arg(long)]
    ayah: Option<u16>,
    /// Emit a versioned JSON document.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let Some(Command::Quran {
        command: QuranCommand::Read(options),
    }) = Options::parse().command
    else {
        return finish_output(Options::command().print_help());
    };

    match read(options) {
        Ok(output) => finish_output(io::stdout().lock().write_all(&output)),
        Err((status, message)) => {
            eprintln!("{message}");
            ExitCode::from(status)
        }
    }
}

fn read(options: ReadOptions) -> Result<Vec<u8>, (u8, String)> {
    let surah = SurahId::try_from(options.surah).map_err(|error| (2, error.to_string()))?;
    let reader = Reader::open(options.edition).map_err(|error| (1, error.to_string()))?;
    let edition = reader.edition();
    let verses = if let Some(ayah) = options.ayah {
        let reference = VerseRef::new(edition.numbering, surah, ayah)
            .map_err(|error| (2, error.to_string()))?;
        std::slice::from_ref(
            reader
                .verse(reference)
                .map_err(|error| (1, error.to_string()))?,
        )
    } else {
        reader
            .surah(surah)
            .map_err(|error| (1, error.to_string()))?
            .verses()
    };

    let translation = options
        .translation
        .map(Reader::open_translation)
        .transpose()
        .map_err(|error| (1, format!("cannot read translation: {error}")))?;
    let mut rows = Vec::with_capacity(verses.len());
    for verse in verses {
        let translated = translation
            .as_ref()
            .map(|reader| reader.verse(verse.reference()))
            .transpose()
            .map_err(|error| (1, format!("cannot read translation: {error}")))?;
        rows.push(ReadVerse {
            arabic: verse,
            translation: translated.map(Verse::text),
        });
    }

    if options.json {
        let document = render_json(surah, edition, &rows, translation.as_ref());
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
