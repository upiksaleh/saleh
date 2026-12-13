use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

pub(crate) type StoreResult<T> = Result<T, Box<dyn Error>>;

pub(crate) fn data_directory() -> StoreResult<PathBuf> {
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

pub(crate) fn create_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)
}

pub(crate) fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    // Opening a directory with fs::File::open is supported on Unix.
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Where downloaded copies may be kept and cleared: `SALEH_CACHE_DIR`, else
/// `cache/` inside `SALEH_DATA_DIR`, else the user's cache directory.
pub(crate) fn cache_directory() -> StoreResult<PathBuf> {
    if let Some(path) = std::env::var_os("SALEH_CACHE_DIR") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("SALEH_CACHE_DIR must be an absolute path".into());
        }
        return Ok(path);
    }
    if std::env::var_os("SALEH_DATA_DIR").is_some() {
        return Ok(data_directory()?.join("cache"));
    }
    let dirs =
        ProjectDirs::from("", "", "Saleh").ok_or("cannot locate the user's cache directory")?;
    Ok(dirs.cache_dir().to_owned())
}
