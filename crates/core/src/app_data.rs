//! The data directory shared by the desktop app and CLI.

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub const BUNDLE_ID: &str = "dev.parallax.app";
/// Environment variable that overrides the platform app data directory.
pub const DATA_DIR_ENV: &str = "PARALLAX_DATA_DIR";
const LEGACY_BUNDLE_ID: &str = "dev.erc.companion";

#[derive(Clone, Copy)]
enum Platform {
    MacOs,
    Windows,
    Unix,
}

impl Platform {
    const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

fn non_empty(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The data directory from [`DATA_DIR_ENV`], when set and non-empty.
pub fn data_dir_override() -> Option<PathBuf> {
    non_empty(std::env::var_os(DATA_DIR_ENV))
}

fn resolve_data_dir(
    platform: Platform,
    mut env: impl FnMut(&str) -> Option<OsString>,
) -> io::Result<PathBuf> {
    if let Some(dir) = non_empty(env(DATA_DIR_ENV)) {
        return Ok(dir);
    }
    let base = match platform {
        Platform::MacOs => non_empty(env("HOME"))
            .map(|home| home.join("Library").join("Application Support"))
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "HOME is not set"))?,
        Platform::Windows => non_empty(env("APPDATA"))
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "APPDATA is not set"))?,
        Platform::Unix => match non_empty(env("XDG_DATA_HOME")) {
            Some(xdg) => xdg,
            None => non_empty(env("HOME"))
                .map(|home| home.join(".local").join("share"))
                .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "HOME is not set"))?,
        },
    };
    Ok(base.join(BUNDLE_ID))
}

/// The shared app data directory, matching Tauri v2's `app_data_dir()` on
/// every platform unless [`DATA_DIR_ENV`] overrides it.
pub fn data_dir() -> io::Result<PathBuf> {
    resolve_data_dir(Platform::current(), |name| std::env::var_os(name))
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

    fn env_from<'a>(vars: &'a [(&'a str, &'a str)]) -> impl FnMut(&str) -> Option<OsString> + 'a {
        move |key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn override_env_takes_precedence_on_every_platform() {
        let vars = [
            (DATA_DIR_ENV, "/custom/parallax"),
            ("HOME", "/Users/ada"),
            ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
            ("XDG_DATA_HOME", "/home/ada/.data"),
        ];
        for platform in [Platform::MacOs, Platform::Windows, Platform::Unix] {
            assert_eq!(
                resolve_data_dir(platform, env_from(&vars)).unwrap(),
                PathBuf::from("/custom/parallax")
            );
        }
    }

    #[test]
    fn empty_override_falls_back_to_platform_default() {
        let vars = [(DATA_DIR_ENV, ""), ("HOME", "/Users/ada")];
        assert_eq!(
            resolve_data_dir(Platform::MacOs, env_from(&vars)).unwrap(),
            PathBuf::from("/Users/ada")
                .join("Library")
                .join("Application Support")
                .join(BUNDLE_ID)
        );
    }

    #[test]
    fn resolves_platform_defaults_matching_tauri() {
        assert_eq!(
            resolve_data_dir(Platform::MacOs, env_from(&[("HOME", "/Users/ada")])).unwrap(),
            PathBuf::from("/Users/ada")
                .join("Library")
                .join("Application Support")
                .join(BUNDLE_ID)
        );
        assert_eq!(
            resolve_data_dir(
                Platform::Windows,
                env_from(&[("APPDATA", r"C:\Users\ada\AppData\Roaming")])
            )
            .unwrap(),
            PathBuf::from(r"C:\Users\ada\AppData\Roaming").join(BUNDLE_ID)
        );
        assert_eq!(
            resolve_data_dir(
                Platform::Unix,
                env_from(&[
                    ("XDG_DATA_HOME", "/home/ada/custom-data"),
                    ("HOME", "/home/ada"),
                ])
            )
            .unwrap(),
            PathBuf::from("/home/ada/custom-data").join(BUNDLE_ID)
        );
        assert_eq!(
            resolve_data_dir(
                Platform::Unix,
                env_from(&[("XDG_DATA_HOME", ""), ("HOME", "/home/ada")])
            )
            .unwrap(),
            PathBuf::from("/home/ada")
                .join(".local")
                .join("share")
                .join(BUNDLE_ID)
        );
    }

    #[test]
    fn missing_platform_env_returns_not_found() {
        assert_eq!(
            resolve_data_dir(Platform::MacOs, env_from(&[]))
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        assert_eq!(
            resolve_data_dir(Platform::Windows, env_from(&[]))
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        assert_eq!(
            resolve_data_dir(Platform::Unix, env_from(&[]))
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
    }
}
