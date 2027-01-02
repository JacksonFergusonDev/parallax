//! A light, read-only look at which books the library holds, for background
//! work that mustn't hold up, or wait for, the app's own [`Library`].
//!
//! [`Library`]: crate::Library

use std::path::{Path, PathBuf};
use std::time::Duration;

use parallax_types::{BookId, FileHash};
use rusqlite::{Connection, OpenFlags, OptionalExtension};

use crate::files::book_dir;
use crate::{Result, format};

/// One book, as far as background work needs to know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueEntry {
    pub id: BookId,
    /// Of the stored file, so an id an older version reused is told apart.
    pub hash: FileHash,
    pub title: String,
    pub authors: Vec<String>,
    /// An EPUB, rather than a comic.
    pub is_epub: bool,
    /// The stored original.
    pub file: PathBuf,
}

fn open(root: &Path) -> Result<Option<Connection>> {
    let database = root.join("library.sqlite");
    if !database.is_file() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    Ok(Some(conn))
}

/// One of the settings of the library at `root`, without opening it.
pub fn setting_at(root: &Path, key: &str) -> Result<Option<String>> {
    let Some(conn) = open(root)? else {
        return Ok(None);
    };
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

/// The books of the library at `root`. A folder with no library yet has none.
pub fn catalogue(root: &Path) -> Result<Vec<CatalogueEntry>> {
    let Some(conn) = open(root)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn
        .prepare("SELECT id, file_hash, title, authors, format = 'epub' FROM books ORDER BY id")?;
    let books = stmt
        .query_map([], |r| {
            let id = r.get(0)?;
            Ok(CatalogueEntry {
                id,
                hash: r.get(1)?,
                title: r.get(2)?,
                authors: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                is_epub: r.get(4)?,
                file: format::stored_file(&book_dir(root, id)),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(books)
}
