//! Types that mean the same to the library, to every device and to the crates
//! below them, so that none has to know about another or pass plain text.
//!
//! The ids that are text are made from it and compared with it:
//!
//! ```
//! use parallax_types::{ContentId, DevicePath};
//! fn remove(_: &DevicePath) {}
//! let path = DevicePath::from("Books/Dune.epub");
//! remove(&path);
//! assert!(path == "Books/Dune.epub");
//! ```
//!
//! but one doesn't compile in another's place:
//!
//! ```compile_fail,E0308
//! use parallax_types::{ContentId, DevicePath};
//! fn remove(_: &DevicePath) {}
//! let id = ContentId::from("Books/Dune.epub");
//! remove(&id);
//! ```
//!
//! nor do two kinds compare:
//!
//! ```compile_fail,E0277
//! use parallax_types::{ContentId, DevicePath};
//! let path = DevicePath::from("Books/Dune.epub");
//! let id = ContentId::from("Books/Dune.epub");
//! assert!(path == id);
//! ```
//!
//! and none turns into plain text, which would let it pass for any other:
//!
//! ```compile_fail,E0308
//! use parallax_types::DevicePath;
//! let path = DevicePath::from("Books/Dune.epub");
//! let text: &str = &path;
//! ```

mod ids;
mod isbn;
mod names;
mod recorded;
mod text_enum;
mod timestamp;

use serde::{Deserialize, Serialize};

pub use ids::{BookId, ContentId, DevicePath, DeviceSerial, FileHash, ImageId};
pub use isbn::{BookCode, Isbn};
pub use names::{Catalog, MarcRole, MetadataSource};
pub use recorded::Recorded;
pub use text_enum::TextEnum;
pub use timestamp::Timestamp;

/// Used by [`text_enum!`] and [`int_id!`], so crates that call it needn't depend on these.
#[doc(hidden)]
#[cfg(feature = "sqlite")]
pub use rusqlite;

/// Which make of e-reader something is, or came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Kobo,
    Kindle,
}

text_enum!(DeviceKind { Kobo = "kobo", Kindle = "kindle" });

/// How far you are in a book, as a device shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ReadStatus {
    Unread,
    Reading,
    Finished,
}

text_enum!(ReadStatus {
    Unread = "unread",
    Reading = "reading",
    Finished = "finished",
});

/// What an annotation made on a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AnnotationKind {
    Highlight,
    Note,
    /// A marked page, called a dogear on a Kobo.
    Bookmark,
    /// Handwriting or a drawing made with a stylus.
    Markup,
}

text_enum!(AnnotationKind {
    Highlight = "highlight",
    Note = "note",
    Bookmark = "bookmark",
    Markup = "markup",
});

/// A choice saved as `on` or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOff {
    On,
    Off,
}

text_enum!(OnOff {
    On = "on",
    Off = "off",
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_the_same_in_json_and_the_database() {
        for status in ReadStatus::ALL {
            assert_eq!(serde_json::to_value(status).unwrap(), status.as_str());
            assert_eq!(ReadStatus::parse(status.as_str()), Some(*status));
        }
        for kind in AnnotationKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
            assert_eq!(AnnotationKind::parse(kind.as_str()), Some(*kind));
        }
        for kind in DeviceKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
        assert_eq!(ReadStatus::parse("Finished"), None);
    }
}
