//! What the app and CLI show for books on a connected device of either kind:
//! the catalogue, library books with a copy there, and what came of removing
//! or importing each one.

use parallax_device::DeviceBook;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct CatalogBook {
    #[serde(flatten)]
    pub book: DeviceBook,
    pub pending_import: bool,
}

/// A library book whose copy is on the connected device.
#[derive(Debug, Clone, Serialize)]
pub struct OnDevice {
    pub book_id: i64,
    pub device_path: String,
    pub content_id: String,
    pub sent_at: String,
    /// The book was edited (metadata or cover) after it was sent.
    pub stale: bool,
    /// A comic on the Kobo as its original CBZ (added from the Kobo), not
    /// a copy Parallax prepared. Updating it changes only its details.
    pub original_comic: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoveOutcome {
    pub content_id: String,
    pub book_id: Option<i64>,
    pub result: Result<(), String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceImport {
    /// Added as a new library book.
    Added {
        book_id: i64,
    },
    /// The library already had this book; the device copy is now linked.
    Linked {
        book_id: i64,
    },
    Skipped {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceImportOutcome {
    pub content_id: String,
    pub title: String,
    pub result: Result<DeviceImport, String>,
}
