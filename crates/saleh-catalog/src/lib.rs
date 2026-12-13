//! Read `saleh.catalog/1` content catalogs: static JSON documents that list
//! recitations, recordings, playlists and reading lists without an application
//! server.
//!
//! The default build parses, validates and verifies catalogs without HTTP,
//! SQLite or audio. Enable `fetch` to download catalogs and `sign` to sign them.
//!
//! ```
//! let root = br#"{"schema":"saleh.catalog/1","id":"demo","title":{"en":"Demo"},
//!   "publisher":{"name":"Demo"},"sequence":1,"media_hosts":["example.org"],
//!   "items":[{"kind":"link","id":"home","title":{"en":"Home"},"url":"https://example.org/"}]}"#;
//! let document = saleh_catalog::parse_root(root).unwrap();
//! let catalog = saleh_catalog::Catalog::assemble(document, Vec::new()).unwrap();
//! assert_eq!(catalog.entries[0].title("id"), "Home");
//! ```

pub mod cache;
mod error;
#[cfg(feature = "fetch")]
pub mod fetch;
pub mod load;
pub mod model;
mod parse;
#[cfg(feature = "sign")]
pub mod sign;
pub mod source;
pub mod text;
pub mod url;
pub mod verify;

pub use cache::Cache;
pub use error::{Error, Problem, Result};
pub use load::{Files, Loaded, load_file, load_with};
pub use model::*;
pub use parse::{
    Catalog, Document, MAX_FILE_BYTES, MAX_ITEMS, MAX_SECTIONS, Shard, parse_root, parse_shard,
};
pub use text::Text;
pub use verify::{Expect, PublicKey, Trust, Verified, verify_root, verify_shard};
