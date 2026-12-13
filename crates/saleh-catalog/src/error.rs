use std::fmt;

use thiserror::Error;

/// One problem found while validating a catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    /// Where the problem is, e.g. `root`, `section mp3quran-id` or `entry jumat`.
    pub location: String,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.message)
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("{what} is larger than {limit} bytes")]
    TooLarge { what: String, limit: u64 },
    #[error("{what} is not valid JSON: {source}")]
    Json {
        what: String,
        source: serde_json::Error,
    },
    #[error("{what} uses schema {found}; update Saleh to read it")]
    NewerSchema { what: String, found: String },
    #[error("invalid catalog:\n{}", list(.0))]
    Invalid(Vec<Problem>),
    #[error("signature check failed: {0}")]
    Signature(String),
    #[error("{what} does not match the SHA-256 or size recorded in the catalog root")]
    Digest { what: String },
    #[error(
        "catalog {id} sequence {found} is older than the {seen} already seen; refusing an older copy"
    )]
    Rollback { id: String, seen: u64, found: u64 },
    #[error("catalog {id} expired at {expires}; refusing a stale copy")]
    Expired { id: String, expires: String },
    #[error("catalog {id} must be signed")]
    Unsigned { id: String },
    #[error("catalog {id} is signed by key {key_id}, but no public key is known for it")]
    UnknownKey { id: String, key_id: String },
    #[error("expected catalog {expected}, found catalog {found}")]
    OtherCatalog { expected: String, found: String },
    #[error("cannot reach {url}: {message}")]
    Network { url: String, message: String },
    #[error("{url} answered HTTP {status}")]
    Http { url: String, status: u16 },
    #[error("{url} was not found")]
    NotFound { url: String },
    #[error("catalogs cannot be downloaded in offline mode")]
    Offline,
    #[error("cannot read or write {what}: {source}")]
    Io {
        what: String,
        source: std::io::Error,
    },
    #[error("catalog {id} is signed by key {found}, not the pinned key {pinned}")]
    KeyChanged {
        id: String,
        pinned: String,
        found: String,
    },
}

fn list(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|p| format!("  {p}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub type Result<T> = std::result::Result<T, Error>;
