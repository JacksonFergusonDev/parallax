//! Where the library and device backups are.

use std::path::PathBuf;

use anyhow::{Context, Result};

/// The desktop app's data folder (Tauri's app data dir on every platform, or
/// `PARALLAX_DATA_DIR`).
fn app_data_dir() -> Result<PathBuf> {
    let dir = parallax_core::app_data::data_dir().context("finding Parallax's data directory")?;
    parallax_core::app_data::migrate(&dir)
        .with_context(|| format!("migrating Parallax data to {}", dir.display()))?;
    Ok(dir)
}

/// The library folder asked for with `--library`, or the desktop app's.
pub fn library_root(library: Option<PathBuf>) -> Result<PathBuf> {
    library.map_or_else(|| Ok(app_data_dir()?.join("library")), Ok)
}

/// Shared with the desktop app so backups from either show up together.
pub fn backup_root() -> Result<PathBuf> {
    Ok(app_data_dir()?.join("device-backups"))
}
