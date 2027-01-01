//! Where books' files are, and telling books apart by what's in them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use parallax_types::{BookId, FileHash};
use rusqlite::OptionalExtension;

use crate::book::book_from_row;
use crate::error::io_err;
use crate::{Book, Library, Result, format};

impl Library {
    pub(crate) fn book_dir(&self, id: BookId) -> PathBuf {
        book_dir(&self.root, id)
    }

    /// The unmodified original: `book.epub`, or `book.cbz` for comics.
    pub fn book_file(&self, id: BookId) -> PathBuf {
        format::stored_file(&self.book_dir(id))
    }

    /// The book made from exactly the file with this [`file_hash`], if any.
    pub fn book_with_hash(&self, hash: &FileHash) -> Result<Option<Book>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM books WHERE file_hash = ?1",
                [hash],
                book_from_row,
            )
            .optional()?)
    }

    /// Each book's file hash, which names it for good, unlike its id.
    pub fn file_hashes(&self) -> Result<HashMap<BookId, FileHash>> {
        let mut stmt = self.conn.prepare("SELECT id, file_hash FROM books")?;
        let hashes = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(hashes)
    }
}

pub(crate) fn book_dir(root: &Path, id: BookId) -> PathBuf {
    root.join("books").join(id.to_string())
}

/// The hash a book's row holds for the file at `path`.
pub fn file_hash(path: &Path) -> Result<FileHash> {
    FileHash::of_file(path)
        .map(|(hash, _)| hash)
        .map_err(|e| io_err(path, e))
}
