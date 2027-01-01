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
mod backfill;
mod book;
mod catalogue;
mod cfi;
mod color;
mod comics;
mod covers;
mod device_copies;
mod edits;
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
mod removal;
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

use rusqlite::Connection;

use crate::error::io_err;

pub use authors::normalize_authors;
pub use book::Book;
pub use catalogue::{CatalogueEntry, catalogue, setting_at};
pub use color::{dominant_color, dominant_colors};
pub use comics::COMICS_KIND;
pub use covers::{BookFiles, CUSTOM_COVER_MAX_HEIGHT, CoverImage, CoverQuality};
pub use device_copies::DeviceCopy;
pub use error::{Error, Result};
pub use files::file_hash;
pub use format::{Direction, Format, Kind};
pub use goodreads::{GoodreadsImport, GoodreadsImportRecord, GoodreadsRow, GoodreadsWrite};
pub use handle::LibraryHandle;
pub use highlights::{
    Highlight, HighlightFilter, HighlightPlace, HighlightSort, Source, is_page, select_highlights,
};
pub use holds::{FileHold, FileHolds};
pub use imports::{ImportOutcome, StagedBook, stage, stage_converted};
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

    pub fn root(&self) -> &Path {
        &self.root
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
