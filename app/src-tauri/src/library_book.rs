//! Books as the windows show them.

use std::path::PathBuf;

use parallax_core::device_books::CatalogBook;
use parallax_library::{Book, Library, Reading};
use serde::Serialize;

use crate::error::{CmdResult, err};

/// A library book plus the absolute path of its cover thumbnail.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct LibraryBook {
    #[serde(flatten)]
    book: Book,
    cover: Option<PathBuf>,
    /// Progress last seen on a device.
    reading: Option<Reading>,
    /// Highlights and notes, from devices and Parallax.
    annotations: usize,
}

/// A book on a device, with its cover cached on this computer.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct DeviceBookView {
    #[serde(flatten)]
    pub entry: CatalogBook,
    pub cover: Option<PathBuf>,
}

pub fn with_cover(lib: &Library, book: Book) -> LibraryBook {
    LibraryBook {
        cover: lib.cover_file(book.id),
        reading: lib.reading(book.id).ok().flatten(),
        annotations: lib.highlight_count(book.id).unwrap_or(0),
        book,
    }
}

/// [`with_cover`] for many books, without a few queries for each.
pub fn with_covers(lib: &Library, books: Vec<Book>) -> CmdResult<Vec<LibraryBook>> {
    Ok(lib
        .listed(books)
        .map_err(err)?
        .into_iter()
        .map(|b| LibraryBook {
            book: b.book,
            cover: b.cover,
            reading: b.reading,
            annotations: b.annotations,
        })
        .collect())
}
