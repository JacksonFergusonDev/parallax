//! What can go wrong with the library.

use std::io;
use std::path::{Path, PathBuf};

use parallax_types::BookId;

use crate::{HighlightId, RuleId};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("library database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Epub(#[from] parallax_epub::Error),
    #[error(transparent)]
    Comic(#[from] parallax_comic::Error),
    #[error("{0} isn't a comic, so it has no reading direction")]
    NotAComic(BookId),
    #[error("no book with id {0}")]
    NotFound(BookId),
    #[error("no highlight with id {0} in this book")]
    HighlightNotFound(HighlightId),
    #[error("no grouping rule with id {0}")]
    RuleNotFound(RuleId),
    #[error("metadata for book {0} changed while the lookup was being applied")]
    MetadataChanged(BookId),
    #[error("title can't be empty")]
    EmptyTitle,
    #[error("not a supported image: {0}")]
    BadImage(String),
    #[error("can't go back to that snapshot: {0}")]
    CannotRestore(String),
    /// Its file is held; see [`FileHolds`](crate::FileHolds).
    #[error("“{0}” is being read or sent. Try again once that's done.")]
    InUse(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn io_err(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}
