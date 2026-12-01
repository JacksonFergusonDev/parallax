//! The data directory shared by the desktop app and CLI.

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub const BUNDLE_ID: &str = "dev.parallax.app";
/// Environment variable that overrides the platform app data directory.
pub const DATA_DIR_ENV: &str = "PARALLAX_DATA_DIR";
const LEGACY_BUNDLE_ID: &str = "dev.erc.companion";

fn resolve_data_dir(
    override_dir: Option<OsString>,
    platform_data: impl FnOnce() -> Option<PathBuf>,
) -> io::Result<PathBuf> {
    if let Some(dir) = override_dir.filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    platform_data()
        .map(|base| base.join(BUNDLE_ID))
        .ok_or_else(|| {
            io::Error::new(
                ErrorKind::NotFound,
                "the system data directory is unavailable",
            )
        })
}

/// The shared platform app data directory unless [`DATA_DIR_ENV`] overrides it.
pub fn data_dir() -> io::Result<PathBuf> {
    resolve_data_dir(std::env::var_os(DATA_DIR_ENV), dirs::data_dir)
}

/// Moves the whole directory before either client opens SQLite. The move
/// keeps the library, backups, and saved window state together. If both
/// directories exist, the current one takes precedence.
pub fn migrate(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(_) => return Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }

    let legacy = dir.with_file_name(LEGACY_BUNDLE_ID);
    match fs::rename(&legacy, dir) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) if dir.is_dir() => Ok(()), // The other client migrated it first.
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_takes_precedence_without_checking_the_platform() {
        let custom = PathBuf::from("custom-library");
        assert_eq!(
            resolve_data_dir(Some(custom.clone().into_os_string()), || unreachable!()).unwrap(),
            custom
        );
    }

    #[test]
    fn empty_override_uses_the_platform_directory() {
        let base = PathBuf::from("platform-data");
        assert_eq!(
            resolve_data_dir(Some(OsString::new()), || Some(base.clone())).unwrap(),
            base.join(BUNDLE_ID)
        );
        assert_eq!(
            resolve_data_dir(None, || None).unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
}
