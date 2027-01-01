//! The local library: imported EPUBs and comics (CBZ) kept unmodified in a
//! managed folder, with their (editable) metadata in SQLite. Edits are applied
//! only when a copy is exported for a device, so originals are never
//! rewritten.
//!
//! Layout under the library root:
//! ```text
//! library.sqlite
//! books/<id>/book.epub     original file, byte for byte (book.cbz for comics)
//! books/<id>/cover.jpg     thumbnail for the grid (optional)
//! books/<id>/custom-cover.jpg  user-chosen cover, applied on export (optional)
//! snapshots/                the database before big changes (see `snapshots`)
//! removed/<stamp>-<id>/     removed books' folders, held for 30 days
//! importing/                books being read before they're added
//! ```

mod authors;
mod book;
mod catalogue;
mod cfi;
mod color;
mod comics;
mod covers;
mod error;
mod files;
mod format;
mod goodreads;
mod handle;
mod highlights;
mod holds;
mod imports;
mod listing;
mod metadata_origins;
#[cfg(any(test, feature = "test-support"))]
mod query_count;
mod rules;
mod schema;
mod similar;
mod snapshots;
mod source;
mod stores;
mod time;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parallax_epub::{Contributor, Epub, Extent, Identifier, MetadataEdit};
use rayon::prelude::*;
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::book::json;
use crate::error::io_err;
use crate::time::now_millis;

pub use authors::normalize_authors;
pub use book::Book;
pub use catalogue::{CatalogueEntry, catalogue, setting_at};
pub use color::{dominant_color, dominant_colors};
pub use comics::COMICS_KIND;
pub use covers::{BookFiles, CUSTOM_COVER_MAX_HEIGHT, CoverImage, CoverQuality};
pub use error::{Error, Result};
pub use files::file_hash;
pub use format::{Direction, Format, Kind};
pub use goodreads::{GoodreadsImport, GoodreadsImportRecord, GoodreadsRow, GoodreadsWrite};
pub use handle::LibraryHandle;
pub use highlights::{
    Highlight, HighlightFilter, HighlightPlace, HighlightSort, Source, is_page, select_highlights,
};
pub use holds::{FileHold, FileHolds};
pub use imports::{StagedBook, stage, stage_converted};
pub use listing::{BookDetail, BookSummary, ListedBook, ListedBookSummary};
pub use metadata_origins::{MetadataField, MetadataOrigin, MetadataOrigins, MetadataSources};
#[cfg(any(test, feature = "test-support"))]
pub use query_count::QueryCount;
pub use rules::{Rule, RuleKind};
pub use snapshots::{REMOVED_KEPT_DAYS, SNAPSHOTS_KEPT, Snapshot, SnapshotRestore, snapshots};
pub use source::{AdjustCover, BookKey, BookSource, BookVersion};
pub use stores::{
    Annotation, DeviceReaderHighlight, HighlightDraft, ReaderHighlight, ReaderPosition, Reading,
};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportOutcome {
    Added {
        book: Book,
        /// Another book with the same ISBN or title and first author.
        possible_duplicate_of: Option<i64>,
    },
    /// The exact same file is already in the library.
    AlreadyInLibrary { book: Book },
}

/// Where a book has been sent.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceCopy {
    pub book_id: i64,
    pub device_serial: String,
    pub device_path: String,
    pub content_id: String,
    pub sent_at: String,
    pub comic_profile: Option<String>,
}

/// Where the settings table keeps the highest id any book has had, so that a
/// removed book's id is never given to another, as `SQLite` would: devices keep
/// the ids of what was sent to them, and work carries ids from step to step.
/// It's with the settings because going back to a snapshot keeps them. It isn't
/// one of them: it's in no list of settings, so nothing shows, exports or resets
/// it. Versions that don't know it leave it alone, but can still reuse an id.
const HIGHEST_ID: &str = "highest_book_id";

pub struct Library {
    root: PathBuf,
    conn: Connection,
    similar: RefCell<Option<similar::SimilarIndex>>,
    holds: Arc<FileHolds>,
}

impl Library {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("books")).map_err(|e| io_err(&root, e))?;
        let conn = Connection::open(root.join("library.sqlite"))?;
        schema::migrate(&conn)?;
        let library = Self {
            root,
            conn,
            similar: RefCell::default(),
            holds: Arc::default(),
        };
        library.tidy_staging();
        library.backfill_contributors();
        library.backfill_extents();
        Ok(library)
    }

    /// Reads contributors for books imported before they were tracked. Best
    /// effort: a book whose EPUB can't be read stays unknown (and untouched).
    fn backfill_contributors(&self) {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id FROM books WHERE contributors IS NULL AND format = 'epub'")
        else {
            return;
        };
        let ids: Vec<i64> = stmt
            .query_map([], |r| r.get(0))
            .map_or_default(|rows| rows.flatten().collect());
        for id in ids {
            if let Ok(epub) = Epub::open(self.book_file(id)) {
                let _ = self.conn.execute(
                    "UPDATE books SET contributors = ?1 WHERE id = ?2",
                    params![json(&epub.metadata().contributors), id],
                );
            }
        }
    }

    /// Reads the publication date and length of books imported before they
    /// were tracked, across cores as this reads every book in full. Best
    /// effort: a book that can't be measured stays unknown.
    fn backfill_extents(&self) {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id FROM books WHERE words IS NULL AND format = 'epub'")
        else {
            return;
        };
        let books: Vec<(i64, PathBuf)> = stmt
            .query_map([], |r| r.get(0))
            .map_or_default(|rows| rows.flatten().collect::<Vec<i64>>())
            .into_iter()
            .map(|id| (id, self.book_file(id)))
            .collect();
        let measured: Vec<(i64, Option<String>, Extent)> = books
            .par_iter()
            .filter_map(|(id, file)| {
                let epub = Epub::open(file).ok()?;
                Some((*id, epub.metadata().published, epub.extent().ok()?))
            })
            .collect();
        let Ok(tx) = self.conn.unchecked_transaction() else {
            return;
        };
        for (id, published, extent) in measured {
            let _ = tx.execute(
                "UPDATE books SET published = ?1, words = ?2, pages = ?3, pages_estimated = ?4
                 WHERE id = ?5",
                params![
                    published,
                    extent.words,
                    extent.pages,
                    extent.pages_estimated,
                    id
                ],
            );
        }
        let _ = tx.commit();
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Which books' files are being read, for waiting until they can be moved.
    pub fn file_holds(&self) -> Arc<FileHolds> {
        self.holds.clone()
    }

    /// Keeps every book's file where it is, for reading them by path.
    pub fn hold_all_files(&self) -> FileHold {
        self.holds.hold(None)
    }

    /// Keeps these books' files where they are, for reading them by path.
    pub fn hold_files(&self, ids: Vec<i64>) -> FileHold {
        self.holds.hold(Some(ids))
    }

    /// Keeps every id meaning the same book, for work that carries ids from one
    /// step to a later one. Books can still be edited, added and removed.
    pub fn hold_ids(&self) -> FileHold {
        self.hold_files(Vec::new())
    }

    /// Notes the highest id any book has had, for [`HIGHEST_ID`]. Call before
    /// books leave the library.
    pub(crate) fn note_highest_id(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value)
             SELECT ?1, CAST(MAX(
                 COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1), 0),
                 COALESCE((SELECT MAX(id) FROM books), 0)) AS TEXT)",
            [HIGHEST_ID],
        )?;
        Ok(())
    }

    pub fn update(&mut self, id: i64, edit: &MetadataEdit) -> Result<Book> {
        let tx = self.conn.unchecked_transaction()?;
        let current = self.book(id)?;
        let mut book = self.write_metadata(id, edit)?;
        for field in MetadataField::ALL {
            if field.locked_by_manual_edit(&current, &book) {
                book.metadata_origins.insert(field, MetadataOrigin::Manual);
            }
        }
        self.write_metadata_origins(&book)?;
        tx.commit()?;
        Ok(book)
    }

    /// Applies metadata from an import without marking it as edited by hand.
    pub fn update_from_import(&mut self, id: i64, edit: &MetadataEdit) -> Result<Book> {
        self.write_metadata(id, edit)
    }

    /// Applies an enrichment and its source in the same transaction.
    pub fn update_from_lookup(
        &mut self,
        expected: &Book,
        edit: &MetadataEdit,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        sources: &MetadataSources,
    ) -> Result<Book> {
        let tx = self.conn.unchecked_transaction()?;
        let id = expected.id;
        let current = self.book(id)?;
        if current != *expected {
            return Err(Error::MetadataChanged(id));
        }
        self.write_metadata(id, edit)?;
        let mut book = self.write_details(id, identifiers, publisher, description, None)?;
        for (&field, sources) in sources {
            if !sources.is_empty() && field.changed(&current, &book) {
                let mut sources = sources.clone();
                if field == MetadataField::Tags
                    && let Some(MetadataOrigin::Lookup(previous)) =
                        book.metadata_origins.get(&field)
                {
                    sources.extend(previous.iter().cloned());
                }
                sources.sort();
                sources.dedup();
                book.metadata_origins
                    .insert(field, MetadataOrigin::Lookup(sources));
            }
        }
        self.write_metadata_origins(&book)?;
        tx.commit()?;
        Ok(book)
    }

    fn write_metadata_origins(&self, book: &Book) -> Result<()> {
        self.conn.execute(
            "UPDATE books SET metadata_origins = ?1 WHERE id = ?2",
            params![json(&book.metadata_origins), book.id],
        )?;
        Ok(())
    }

    fn write_metadata(&self, id: i64, edit: &MetadataEdit) -> Result<Book> {
        let title = edit.title.trim();
        if title.is_empty() {
            return Err(Error::EmptyTitle);
        }
        let clean = |v: &[String]| -> Vec<String> {
            v.iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let opt = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let changed = self.conn.execute(
            "UPDATE books SET title = ?1, authors = ?2, series = ?3, series_index = ?4, tags = ?5, modified_at = ?6
             WHERE id = ?7",
            params![
                title,
                json(&clean(&edit.authors)),
                opt(&edit.series),
                opt(&edit.series).and(opt(&edit.series_index)),
                json(&clean(&edit.tags)),
                now_millis(),
                id
            ],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        if let Some(contributors) = &edit.contributors {
            let clean: Vec<Contributor> = contributors
                .iter()
                .filter(|c| !c.name.trim().is_empty())
                .map(|c| Contributor {
                    name: c.name.trim().to_owned(),
                    role: match c.role.trim() {
                        "" => "ctb".to_owned(),
                        r => r.to_lowercase(),
                    },
                })
                .collect();
            self.conn.execute(
                "UPDATE books SET contributors = ?1 WHERE id = ?2",
                params![json(&clean), id],
            )?;
        }
        self.book(id)
    }

    /// Replaces a book's tags without marking it edited, for tidying names
    /// (the Kobo doesn't show tags, so copies sent there stay current).
    pub fn retag(&mut self, id: i64, tags: &[String]) -> Result<Book> {
        let changed = self.conn.execute(
            "UPDATE books SET tags = ?1 WHERE id = ?2",
            params![json(&tags), id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        self.book(id)
    }

    /// Fills in what the library doesn't know yet: identifiers with a scheme
    /// it lacks, and an empty publisher, description or language. Nothing it
    /// already has is replaced.
    pub fn fill_details(
        &mut self,
        id: i64,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        language: Option<&str>,
    ) -> Result<Book> {
        self.write_details(id, identifiers, publisher, description, language)
    }

    fn write_details(
        &self,
        id: i64,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        language: Option<&str>,
    ) -> Result<Book> {
        let mut book = self.book(id)?;
        for new in identifiers {
            let Some(scheme) = new.scheme.as_deref() else {
                continue;
            };
            if book.identifier(&[scheme]).is_none() && !new.value.trim().is_empty() {
                book.identifiers.push(new.clone());
            }
        }
        let fill = |current: Option<String>, new: Option<&str>| {
            current.filter(|c| !c.trim().is_empty()).or_else(|| {
                new.map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
            })
        };
        self.conn.execute(
            "UPDATE books SET identifiers = ?1, publisher = ?2, description = ?3, language = ?4
             WHERE id = ?5",
            params![
                json(&book.identifiers),
                fill(book.publisher, publisher),
                fill(book.description, description),
                fill(book.language, language),
                id
            ],
        )?;
        self.book(id)
    }

    /// Removes a book. Its files are held for [`REMOVED_KEPT_DAYS`], so going
    /// back to a snapshot from before this brings it back.
    pub fn remove(&mut self, id: i64) -> Result<()> {
        let book = self.book(id)?;
        if self.holds.any(Some(&[id])) {
            return Err(Error::InUse(book.title));
        }
        let hash: String =
            self.conn
                .query_row("SELECT file_hash FROM books WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
        let transaction = self.conn.unchecked_transaction()?;
        self.note_highest_id()?;
        transaction.execute("DELETE FROM books WHERE id = ?1", [id])?;
        let held = self.hold_book_dir(id, &hash, &book.title)?;
        if let Err(error) = transaction.commit() {
            if let Some(held) = held {
                let dir = self.book_dir(id);
                fs::rename(held, &dir).map_err(|e| io_err(&dir, e))?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    /// Puts the book's broken links and cover page right from now on, or goes
    /// back to the book as it was imported. Copies on devices count as out of
    /// date either way.
    pub fn set_repaired(&mut self, id: i64, repaired: bool) -> Result<Book> {
        self.conn.execute(
            "UPDATE books SET repaired = ?1, modified_at = ?2 WHERE id = ?3 AND repaired != ?1",
            params![repaired, now_millis(), id],
        )?;
        self.book(id)
    }

    /// Links a book to a copy already on a device, as of now. For a copy made
    /// from the library, see [`Library::record_sent`].
    pub fn record_device_copy(
        &self,
        book_id: i64,
        device_serial: &str,
        device_path: &str,
        content_id: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO device_copies
                 (book_id, device_serial, device_path, content_id, sent_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                book_id,
                device_serial,
                device_path,
                content_id,
                now_millis()
            ],
        )?;
        Ok(())
    }

    pub fn device_copies(&self, device_serial: &str) -> Result<Vec<DeviceCopy>> {
        let mut stmt = self.conn.prepare(
            "SELECT book_id, device_serial, device_path, content_id, sent_at, comic_profile FROM device_copies WHERE device_serial = ?1",
        )?;
        let copies = stmt
            .query_map([device_serial], |r| {
                Ok(DeviceCopy {
                    book_id: r.get(0)?,
                    device_serial: r.get(1)?,
                    device_path: r.get(2)?,
                    content_id: r.get(3)?,
                    sent_at: r.get(4)?,
                    comic_profile: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(copies)
    }

    /// Forgets that a book is on a device (after removing it there).
    pub fn remove_device_copy(&self, book_id: i64, device_serial: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM device_copies WHERE book_id = ?1 AND device_serial = ?2",
            params![book_id, device_serial],
        )?;
        Ok(())
    }
}

fn similarity_key(title: &str, authors: &[String]) -> String {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    format!(
        "{}|{}",
        norm(title),
        norm(authors.first().map_or("", String::as_str))
    )
}
