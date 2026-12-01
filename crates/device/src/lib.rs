//! Types shared by every e-reader backend. Backends (Kobo and Kindle)
//! describe what they can do through [`Capabilities`] so the UI can tell
//! on-device changes apart from local-only organisation without checking the
//! device type.

mod volumes;
#[cfg(windows)]
mod win_volume;

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub use volumes::{Volume, available_space, eject_volume, mounted_volumes, volumes_in_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Kobo,
    Kindle,
}

/// How the computer reaches the device's storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Mounted as a drive (USB mass storage).
    Drive,
    /// Media Transfer Protocol, used by recent Kindles. Not a drive.
    Mtp,
}

/// What a connected device supports natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    /// Collections the user sees on the device itself.
    pub native_collections: bool,
    /// Series name and number shown on the device.
    pub series: bool,
    /// Read status, percentage and last-read date.
    pub reading_progress: bool,
    /// Accumulated reading time per book.
    pub reading_time: bool,
}

/// Where a device's screen size came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenSource {
    /// A known model's published screen size.
    Model,
    /// Measured from the device's own full-screen cover images.
    Covers,
    /// Nothing better was available, so a common size was assumed.
    Assumed,
}

/// The screen pages are prepared for, in portrait pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// A colour panel (Kaleido) rather than black and white.
    pub colour: bool,
    pub source: ScreenSource,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub kind: DeviceKind,
    /// Human-readable model, e.g. "Kobo Libra 2".
    pub model: String,
    pub firmware: String,
    pub serial: String,
    /// Where the device's storage is mounted on this computer. For an MTP
    /// device, which has no mount point, an `mtp:` key that identifies it.
    pub mount: PathBuf,
    pub transport: Transport,
    pub capabilities: Capabilities,
    pub screen: Screen,
    /// Why the app won't change this device (an untested model, firmware or
    /// database); `None` when it will. Reading still works.
    pub read_only: Option<String>,
    /// Why the app can't open the device at all (another app holds an MTP
    /// Kindle); `None` when it can.
    pub unavailable: Option<String>,
    /// A device of this model has been through the hardware checks. An
    /// untested one can still be changed when `read_only` is `None`: that
    /// verdict comes from its database, not its model.
    pub tested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadStatus {
    Unread,
    Reading,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceBook {
    /// Stable device-side identifier (Kobo: `ContentID`).
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    /// Path relative to the mount point for sideloaded books; `None` for
    /// store books whose files the user can't manage directly.
    pub path: Option<String>,
    pub sideloaded: bool,
    pub series: Option<String>,
    pub series_number: Option<String>,
    pub read_status: ReadStatus,
    /// 0–100.
    pub percent_read: u8,
    pub last_read: Option<DateTime<Utc>>,
    pub reading_time_secs: Option<u64>,
    /// When the book arrived on the device.
    pub added: Option<DateTime<Utc>>,
    pub file_size: Option<u64>,
    pub collections: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Collection {
    pub name: String,
    pub book_count: usize,
}

/// Identifies a Windows volume independently of its label or drive letter.
#[cfg(windows)]
pub fn windows_volume_id(mount: &Path) -> Option<String> {
    let name = win_volume::volume_name(mount).ok()?;
    Some(String::from_utf16_lossy(&name).to_ascii_lowercase())
}

/// Builds a SQLite `file:` URI for `path` with an optional query string (for
/// example `"immutable=1"`). Handles POSIX paths, Windows drive and verbatim
/// (`\\?\`, `\\?\UNC\`) paths, UNC paths, and URI-special characters (`%`, `?`,
/// `#`).
pub fn sqlite_file_uri(path: &Path, query: &str) -> String {
    sqlite_uri(path.to_string_lossy().as_ref(), query, cfg!(windows))
}

fn sqlite_uri(path: &str, query: &str, windows: bool) -> String {
    let normalized = if windows {
        let path = path.replace('\\', "/");
        let verbatim = path.strip_prefix("//?/");
        let path = verbatim.unwrap_or(&path);
        if verbatim.is_some()
            && let Some((prefix, share)) = path.split_once('/')
            && prefix.eq_ignore_ascii_case("UNC")
        {
            format!("//{share}")
        } else if path.as_bytes().get(1..3) == Some(b":/")
            && path.as_bytes()[0].is_ascii_alphabetic()
        {
            format!("/{path}")
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };

    let mut encoded = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            '?' => encoded.push_str("%3f"),
            '#' => encoded.push_str("%23"),
            _ => encoded.push(ch),
        }
    }

    // Encode an empty authority even for a UNC path. SQLite otherwise
    // interprets the server name as an authority and rejects it.
    let prefix = if encoded.starts_with('/') {
        "file://"
    } else {
        "file:"
    };

    if query.is_empty() {
        format!("{prefix}{encoded}")
    } else {
        format!("{prefix}{encoded}?{query}")
    }
}

/// Whether `name` is a Windows reserved device name (`CON`, `PRN`, `AUX`,
/// `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), ignoring extensions, case, and
/// trailing spaces or dots.
pub fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    match stem.len() {
        3 => {
            stem.eq_ignore_ascii_case("CON")
                || stem.eq_ignore_ascii_case("PRN")
                || stem.eq_ignore_ascii_case("AUX")
                || stem.eq_ignore_ascii_case("NUL")
        }
        4 => {
            let bytes = stem.as_bytes();
            let prefix = &bytes[..3];
            let digit = bytes[3];
            (prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT"))
                && (b'1'..=b'9').contains(&digit)
        }
        _ => false,
    }
}

/// Adds `_` after a Windows reserved device name's stem, so `CON` becomes
/// `CON_` and `nul.cbz` becomes `nul_.cbz`. Other names are left alone.
pub fn avoid_windows_reserved_name(name: &mut String) {
    if is_windows_reserved_name(name) {
        match name.find('.') {
            Some(dot) => name.insert(dot, '_'),
            None => name.push('_'),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn sqlite_uri_preserves_posix_paths_and_escapes_query_delimiters() {
        assert_eq!(
            sqlite_file_uri(Path::new(r"/tmp/a\b?c#d%e.sqlite"), "immutable=1"),
            r"file:///tmp/a\b%3fc%23d%25e.sqlite?immutable=1"
        );
        assert_eq!(
            sqlite_file_uri(Path::new("relative/db.sqlite"), ""),
            "file:relative/db.sqlite"
        );
    }

    #[test]
    fn sqlite_uri_uses_empty_authority_on_windows() {
        for (path, expected) in [
            (r"C:\Users\me\a.sqlite", "file:///C:/Users/me/a.sqlite"),
            (r"UNC\relative.sqlite", "file:UNC/relative.sqlite"),
            (r"\\?\C:\Users\me\a.sqlite", "file:///C:/Users/me/a.sqlite"),
            (r"\\server\share\a.sqlite", "file:////server/share/a.sqlite"),
            (
                r"\\?\UNC\server\share\a.sqlite",
                "file:////server/share/a.sqlite",
            ),
        ] {
            assert_eq!(sqlite_uri(path, "", true), expected);
        }
    }

    #[test]
    fn detects_windows_reserved_device_names() {
        for name in [
            "CON",
            "con",
            "Prn.txt",
            "AUX.kepub.epub",
            "nul   ",
            "NUL .epub",
            "COM1",
            "com9.azw3",
            "LPT1",
            "lpt9.cbz",
        ] {
            assert!(is_windows_reserved_name(name), "expected reserved: {name}");
        }
        for name in [
            "",
            ".",
            "CON_",
            "CONSOLE",
            "COM0",
            "COM10",
            "LPT0",
            "LPT10",
            "book.epub",
            "my_con.epub",
        ] {
            assert!(!is_windows_reserved_name(name), "expected safe: {name}");
        }
    }
}
