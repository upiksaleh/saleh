//! Last valid copies of downloaded catalogs, keyed by URL and schema.
//!
//! The cache may be cleared at any time; what the user trusts lives in the
//! profile, not here.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::load::{Files, Loaded, load_with, read_limited};
use crate::model::SCHEMA;
use crate::verify::{Expect, sha256_hex};

pub struct Cache {
    directory: PathBuf,
}

impl Cache {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn slot(&self, url: &str) -> PathBuf {
        let key = sha256_hex(format!("{url}\n{SCHEMA}").as_bytes());
        self.directory.join("catalogs").join(&key[..32])
    }

    /// Replace the cached copy for `url` with `files`.
    pub fn store(&self, url: &str, files: &Files) -> Result<()> {
        let slot = self.slot(url);
        let parent = slot.parent().expect("slot has a parent");
        let io = |what: &Path| {
            let what = what.display().to_string();
            move |source| Error::Io { what, source }
        };
        create_private_dir(parent).map_err(io(parent))?;
        let staging = parent.join(format!(
            "{}.new-{}",
            slot.file_name().unwrap().to_string_lossy(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&staging);
        create_private_dir(&staging.join("sections")).map_err(io(&staging))?;
        fs::write(staging.join("catalog.json"), &files.root).map_err(io(&staging))?;
        if let Some(signature) = &files.signature {
            fs::write(staging.join("catalog.json.minisig"), signature).map_err(io(&staging))?;
        }
        for (id, bytes) in &files.shards {
            fs::write(staging.join("sections").join(format!("{id}.json")), bytes)
                .map_err(io(&staging))?;
        }
        let old = parent.join(format!(
            "{}.old-{}",
            slot.file_name().unwrap().to_string_lossy(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&old);
        if slot.exists() {
            fs::rename(&slot, &old).map_err(io(&slot))?;
        }
        fs::rename(&staging, &slot).map_err(io(&slot))?;
        let _ = fs::remove_dir_all(&old);
        Ok(())
    }

    /// Load the cached copy for `url`, accepting it after `expires`.
    /// Returns `None` when nothing is cached.
    pub fn load(&self, url: &str, expect: &Expect<'_>) -> Result<Option<Loaded>> {
        let slot = self.slot(url);
        let root = match read_limited(&slot.join("catalog.json")) {
            Ok(bytes) => bytes,
            Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        let signature = read_limited(&slot.join("catalog.json.minisig"))
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        let expect = Expect {
            allow_expired: true,
            ..expect.clone()
        };
        load_with(root, signature, &expect, |section| {
            read_limited(&slot.join("sections").join(format!("{}.json", section.id)))
        })
        .map(Some)
    }

    pub fn remove(&self, url: &str) -> Result<()> {
        let slot = self.slot(url);
        match fs::remove_dir_all(&slot) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Io {
                what: slot.display().to_string(),
                source: e,
            }),
            _ => Ok(()),
        }
    }
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)
}
