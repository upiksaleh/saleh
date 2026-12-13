//! Read a catalog root together with its signature and shards.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::model::Section;
use crate::parse::{Catalog, MAX_FILE_BYTES};
use crate::url::relative_path;
use crate::verify::{Expect, Trust, verify_root, verify_shard};

/// The bytes a catalog was read from, kept so it can be cached as is.
#[derive(Clone, Debug, Default)]
pub struct Files {
    pub root: Vec<u8>,
    pub signature: Option<String>,
    /// `(section id, bytes)` in root order.
    pub shards: Vec<(String, Vec<u8>)>,
}

/// A catalog that passed every check.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub catalog: Catalog,
    pub trust: Trust,
    pub key_id: Option<String>,
    /// `expires` has passed; only possible for cached copies.
    pub expired: bool,
    pub files: Files,
}

/// Verify `root` and `signature`, then read and verify each shard with `shard`.
pub fn load_with(
    root: Vec<u8>,
    signature: Option<String>,
    expect: &Expect<'_>,
    mut shard: impl FnMut(&Section) -> Result<Vec<u8>>,
) -> Result<Loaded> {
    let verified = verify_root(&root, signature.as_deref(), expect)?;
    let mut shards = Vec::new();
    let mut files = Vec::new();
    for section in &verified.document.root.sections {
        let bytes = shard(section)?;
        shards.push(verify_shard(&bytes, &verified.document, section)?);
        files.push((section.id.clone(), bytes));
    }
    let catalog = Catalog::assemble(verified.document, shards)?;
    Ok(Loaded {
        catalog,
        trust: verified.trust,
        key_id: verified.key_id,
        expired: verified.expired,
        files: Files {
            root,
            signature,
            shards: files,
        },
    })
}

/// Read a catalog from a local root file. The signature, if any, is the
/// `.minisig` file beside it; shards are read relative to its directory.
pub fn load_file(path: &Path, expect: &Expect<'_>) -> Result<Loaded> {
    let root = read_limited(path)?;
    let signature_path = PathBuf::from(format!("{}.minisig", path.display()));
    let signature =
        match read_limited(&signature_path) {
            Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| {
                Error::Signature(format!("{} is not text", signature_path.display()))
            })?),
            Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
    let directory = path.parent().unwrap_or(Path::new("."));
    load_with(root, signature, expect, |section| {
        if !relative_path(&section.href) {
            return Err(Error::Digest {
                what: format!("section {} ({})", section.id, section.href),
            });
        }
        read_limited(&directory.join(&section.href))
    })
}

pub(crate) fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let io = |source| Error::Io {
        what: path.display().to_string(),
        source,
    };
    let file = fs::File::open(path).map_err(io)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::TooLarge {
            what: path.display().to_string(),
            limit: MAX_FILE_BYTES,
        });
    }
    Ok(bytes)
}
