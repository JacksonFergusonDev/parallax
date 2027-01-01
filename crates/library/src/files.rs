//! Where books' files are, and telling books apart by what's in them.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

use crate::book::book_from_row;
use crate::error::io_err;
use crate::{Book, Library, Result, format};

impl Library {
    pub(crate) fn book_dir(&self, id: i64) -> PathBuf {
        book_dir(&self.root, id)
    }

    /// The unmodified original: `book.epub`, or `book.cbz` for comics.
    pub fn book_file(&self, id: i64) -> PathBuf {
        format::stored_file(&self.book_dir(id))
    }

    /// The book made from exactly the file with this [`file_hash`], if any.
    pub fn book_with_hash(&self, hash: &str) -> Result<Option<Book>> {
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
    pub fn file_hashes(&self) -> Result<HashMap<i64, String>> {
        let mut stmt = self.conn.prepare("SELECT id, file_hash FROM books")?;
        let hashes = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(hashes)
    }
}

pub(crate) fn book_dir(root: &Path, id: i64) -> PathBuf {
    root.join("books").join(id.to_string())
}

/// The hash a book's row holds for the file at `path`.
pub fn file_hash(path: &Path) -> Result<String> {
    hash_file(path).map(|(hash, _)| hash)
}

fn hash_file(path: &Path) -> Result<(String, u64)> {
    let mut file = fs::File::open(path).map_err(|e| io_err(path, e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|e| io_err(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((hex, size))
}
