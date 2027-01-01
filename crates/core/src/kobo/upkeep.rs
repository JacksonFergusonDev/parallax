//! Looking after a Kobo: what Parallax has done to it, and what to clean up.

use std::path::Path;

use parallax_device_kobo::{
    BookCheck, DeviceOp, DeviceState, DuplicateCollection, KoboDevice, Mismatch,
    duplicate_collections, files_not_in_database, merge_duplicate_collections, missing_files,
    orphaned_images,
};
use parallax_types::ContentId;
use serde::Serialize;

/// What "Check this Kobo" found. Only reads the device.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Health {
    /// Entries whose file is gone: they show as books that won't open.
    pub missing_files: Vec<Mismatch>,
    /// Files not in the database: sent since the last eject, or files Nickel
    /// couldn't import.
    pub not_imported: Vec<Mismatch>,
    pub duplicate_collections: Vec<DuplicateCollection>,
    /// Cached covers of books no longer on the Kobo.
    pub orphaned_images: usize,
    pub orphaned_image_bytes: u64,
}

pub fn health(device: &KoboDevice) -> parallax_device_kobo::Result<Health> {
    let images = orphaned_images(device)?;
    Ok(Health {
        missing_files: missing_files(device)?,
        not_imported: files_not_in_database(device)?,
        duplicate_collections: duplicate_collections(device.open_db()?.connection())?,
        orphaned_image_bytes: images
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum(),
        orphaned_images: images.len(),
    })
}

/// Merges same-named collections in one backed-up write session. Returns
/// how many copies were removed.
pub fn merge_collections(
    device: &KoboDevice,
    backup_root: &Path,
) -> parallax_device_kobo::Result<usize> {
    if duplicate_collections(device.open_db()?.connection())?.is_empty() {
        return Ok(0);
    }
    let mut writer = device.open_writer(backup_root)?;
    let removed = writer.transaction(merge_duplicate_collections);
    if let Ok(n) = removed {
        writer.log(
            parallax_device_kobo::LogEntry::new(DeviceOp::Collection)
                .detail(format!("merged duplicate collections ({n} copies removed)")),
        );
    }
    writer.close()?;
    removed
}

/// What Parallax's `/.parallax/` records say about a Kobo.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct History {
    #[serde(flatten)]
    pub state: DeviceState,
    /// ContentIDs of Parallax-written books changed by something else since.
    pub changed: Vec<ContentId>,
    /// ContentIDs of Parallax-written books no longer on the device.
    pub missing: Vec<ContentId>,
}

/// Reads the records, keeping the newest `log_entries` of the log. Only reads
/// the device.
pub fn history(device: &KoboDevice, log_entries: usize) -> History {
    let mut state = device.parallax_state();
    state.log.truncate(log_entries);
    let (mut changed, mut missing) = (Vec::new(), Vec::new());
    for (id, check) in state.check(device.mount()) {
        match check {
            BookCheck::Unchanged => {}
            BookCheck::Changed => changed.push(id),
            BookCheck::Missing => missing.push(id),
        }
    }
    History {
        state,
        changed,
        missing,
    }
}
