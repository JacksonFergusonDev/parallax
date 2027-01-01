//! Types shared by every e-reader backend. Backends (Kobo and Kindle)
//! describe what they can do through [`Capabilities`] so the UI can tell
//! on-device changes apart from local-only organisation without checking the
//! device type.

mod volumes;
#[cfg(windows)]
mod win_volume;

#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub use volumes::{Volume, available_space, eject_volume, mounted_volumes, volumes_in_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Kobo,
    Kindle,
}

/// How the computer reaches the device's storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Mounted as a drive (USB mass storage).
    Drive,
    /// Media Transfer Protocol, used by recent Kindles. Not a drive.
    Mtp,
}

/// What a connected device supports natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// A colour panel (Kaleido) rather than black and white.
    pub colour: bool,
    pub source: ScreenSource,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
    /// The screen comics are prepared for, in portrait pixels.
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
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ReadStatus {
    Unread,
    Reading,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
