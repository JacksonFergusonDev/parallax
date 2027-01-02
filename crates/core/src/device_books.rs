//! What the app and CLI show for books on a connected device of either kind:
//! the catalogue, library books with a copy there, and what came of removing
//! or importing each one.

use parallax_device::DeviceBook;
use parallax_types::{BookId, ContentId, DevicePath, Timestamp};
use serde::Serialize;

use crate::ingest;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CatalogBook {
    #[serde(flatten)]
    pub book: DeviceBook,
    pub pending_import: bool,
}

/// A library book whose copy is on the connected device.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct OnDevice {
    pub book_id: BookId,
    pub device_path: DevicePath,
    pub content_id: ContentId,
    pub sent_at: Timestamp,
    /// The book was edited (metadata or cover) after it was sent.
    pub stale: bool,
    /// A comic on the Kobo as its original CBZ (added from the Kobo), not
    /// a copy Parallax prepared. Updating it changes only its details.
    pub original_comic: bool,
}

/// Why a book wasn't removed, from whichever device it's on.
#[derive(Debug, thiserror::Error)]
pub enum RemoveError {
    #[error(transparent)]
    Kobo(#[from] parallax_device_kobo::Error),
    #[error(transparent)]
    Kindle(#[from] parallax_device_kindle::Error),
}

type RemoveResult<E> = Result<(), E>;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct RemoveOutcome {
    pub content_id: ContentId,
    pub book_id: Option<BookId>,
    #[serde(serialize_with = "crate::wire::result")]
    #[cfg_attr(feature = "bindings", specta(type = RemoveResult<String>))]
    pub result: RemoveResult<RemoveError>,
}
const _: fn(RemoveOutcome) -> RemoveResult<RemoveError> = |outcome| outcome.result;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceImport {
    /// Added as a new library book.
    Added {
        book_id: BookId,
    },
    /// The library already had this book; the device copy is now linked.
    Linked {
        book_id: BookId,
    },
    Skipped {
        reason: String,
    },
}

/// Why a book on a device wasn't added to the library.
#[derive(Debug, thiserror::Error)]
pub enum DeviceImportError {
    #[error(transparent)]
    Import(#[from] ingest::Error),
    /// The book couldn't be copied from the Kindle. A Kobo's books are read as
    /// files, so one that can't be read is an [`ingest::Error`].
    #[error(transparent)]
    Kindle(#[from] parallax_device_kindle::Error),
}

impl From<parallax_library::Error> for DeviceImportError {
    fn from(error: parallax_library::Error) -> Self {
        Self::Import(error.into())
    }
}

impl From<std::io::Error> for DeviceImportError {
    fn from(error: std::io::Error) -> Self {
        Self::Import(error.into())
    }
}

type DeviceImportResult<E> = Result<DeviceImport, E>;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DeviceImportOutcome {
    pub content_id: ContentId,
    pub title: String,
    #[serde(serialize_with = "crate::wire::result")]
    #[cfg_attr(feature = "bindings", specta(type = DeviceImportResult<String>))]
    pub result: DeviceImportResult<DeviceImportError>,
}
const _: fn(DeviceImportOutcome) -> DeviceImportResult<DeviceImportError> =
    |outcome| outcome.result;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_serialize_failures_as_their_message() {
        let removed = |result| RemoveOutcome {
            content_id: "a".into(),
            book_id: None,
            result,
        };
        let gone = parallax_device_kindle::Error::NotFound("documents/a.azw3".into());
        assert_eq!(
            serde_json::to_string(&removed(Err(gone.into()))).unwrap(),
            r#"{"content_id":"a","book_id":null,"result":{"Err":"documents/a.azw3 isn't on the Kindle"}}"#
        );
        assert_eq!(
            serde_json::to_string(&removed(Ok(()))).unwrap(),
            r#"{"content_id":"a","book_id":null,"result":{"Ok":null}}"#
        );
        let imported = DeviceImportOutcome {
            content_id: "a".into(),
            title: "Dune".into(),
            result: Err(parallax_library::Error::NotFound(BookId::new(7)).into()),
        };
        assert_eq!(
            serde_json::to_string(&imported).unwrap(),
            r#"{"content_id":"a","title":"Dune","result":{"Err":"no book with id 7"}}"#
        );
    }
}
