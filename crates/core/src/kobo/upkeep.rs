//! Checking a Kobo for things to clean up.

use std::path::Path;

use parallax_device_kobo::{
    DuplicateCollection, KoboDevice, Mismatch, duplicate_collections, files_not_in_database,
    merge_duplicate_collections, missing_files, orphaned_images,
};
use serde::Serialize;

/// What "Check this Kobo" found. Only reads the device.
#[derive(Debug, Clone, Serialize)]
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
            parallax_device_kobo::LogEntry::new("collection")
                .detail(format!("merged duplicate collections ({n} copies removed)")),
        );
    }
    writer.close()?;
    removed
}
