use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use saleh_catalog::Timestamp;
use saleh_catalog_gen::{Fixture, Live, Options, Source, build, write};

/// Build the built-in Saleh catalog from MP3Quran v4.
///
/// Prints `changed SEQUENCE ENTRIES` after writing new files, or
/// `unchanged SEQUENCE ENTRIES` when --previous still holds. Sign the written
/// catalog.json afterwards with `saleh catalog sign`.
#[derive(Parser)]
struct Args {
    /// Directory for catalog.json and its shard.
    #[arg(long)]
    out: PathBuf,
    /// Read saved MP3Quran responses from this directory instead of the API.
    #[arg(long)]
    fixture: Option<PathBuf>,
    /// The catalog.json published last time.
    #[arg(long)]
    previous: Option<PathBuf>,
    /// Name languages, comma separated; the first lists the reciters.
    #[arg(long, default_value = "en,ar,id", value_delimiter = ',')]
    languages: Vec<String>,
    /// Mirror URL of catalog.json, repeatable.
    #[arg(long = "mirror")]
    mirrors: Vec<String>,
    /// Build time in RFC 3339, for reproducible output.
    #[arg(long)]
    now: Option<String>,
}

fn run(args: Args) -> Result<String, String> {
    let now = match &args.now {
        Some(text) => serde_json::from_value::<Timestamp>(serde_json::json!(text))
            .map_err(|e| format!("--now: {e}"))?
            .unix_seconds(),
        None => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs() as i64,
    };
    let previous = match &args.previous {
        Some(path) if path.exists() => {
            Some(fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
        }
        _ => None,
    };
    let mut source: Box<dyn Source> = match args.fixture {
        Some(dir) => Box::new(Fixture(dir)),
        None => Box::new(Live::default()),
    };
    let options = Options {
        languages: args.languages,
        now,
        previous,
        mirrors: args.mirrors,
    };
    let output = build(source.as_mut(), &options)?;
    if output.changed {
        write(&output, &args.out, now)?;
    }
    Ok(format!(
        "{} {} {}",
        if output.changed {
            "changed"
        } else {
            "unchanged"
        },
        output.sequence,
        output.entries
    ))
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("catalog-gen: {error}");
            ExitCode::FAILURE
        }
    }
}
