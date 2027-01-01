//! "Tune up library" and "Repair books": fixes that need no decision.
//!
//! Repairing marks books whose broken links and cover pages can be put right,
//! so the copies that are read, sent and exported have working ones (see
//! [`parallax_epub::repairs`]). Tuning up also gives genres their standard
//! names and then saves the metadata that's sure to be right, a few books at
//! a time. It saves one snapshot at the start, so going back to that undoes
//! all of it.

use std::collections::HashMap;

use parallax_epub::{RepairCounts, repairs};
use parallax_library::{Book, Error, Format, Library, LibraryHandle, SnapshotOp};
use parallax_types::BookId;
use serde::Serialize;

use crate::enhance::{Accepted, save};
use crate::genres;
use crate::health::read_files;

/// What can be put right in one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BookRepairs {
    pub book_id: BookId,
    #[serde(flatten)]
    pub counts: RepairCounts,
}

/// Which of these books have something to repair. The library is only needed
/// between reading files.
pub fn repairable(
    library: &mut impl LibraryHandle,
    ids: &[BookId],
) -> parallax_library::Result<Vec<BookRepairs>> {
    let found = read_files(library, ids, |book, files| {
        if book.format != Format::Epub || book.repaired {
            return None;
        }
        let counts = repairs(&files.book).ok()?.counts;
        (counts.fixable() > 0).then_some(BookRepairs {
            book_id: book.id,
            counts,
        })
    })?;
    Ok(found
        .into_iter()
        .filter_map(|(_, repairs)| repairs)
        .collect())
}

/// Repairs books found by [`repairable`]; returns them updated.
pub fn repair(library: &mut Library, ids: &[BookId]) -> parallax_library::Result<Vec<Book>> {
    if !ids.is_empty() {
        let count = ids.len();
        let books = if count == 1 { "book" } else { "books" };
        library.snapshot(SnapshotOp::Repair, Some(&format!("{count} {books}")))?;
    }
    ids.iter()
        .map(|&id| library.set_repaired(id, true))
        .collect()
}

/// What tuning up fixed before looking anything up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Started {
    pub repaired: usize,
    /// Books whose genres got their standard names.
    pub retagged: usize,
}

/// Saves a snapshot, then repairs the `repairable` books and tidies genres
/// that are only spelled differently.
pub fn start(
    library: &mut Library,
    repairable: &[BookRepairs],
) -> parallax_library::Result<Started> {
    let tags = genres::plan_tags(library)?;
    let renames: HashMap<&str, &str> = tags
        .iter()
        .filter(|t| t.exact)
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
    if repairable.is_empty() && renames.is_empty() {
        return Ok(Started::default());
    }
    library.snapshot(SnapshotOp::TuneUp, None)?;
    let mut repaired = 0;
    for book in repairable {
        match library.set_repaired(book.book_id, true) {
            Ok(_) => repaired += 1,
            // Removed since its file was read.
            Err(Error::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Started {
        repaired,
        retagged: genres::rename_tags(library, &renames)?,
    })
}

/// Saves metadata found while tuning up. Pass `snapshot = true` when
/// [`start`] changed nothing and this is the first batch that writes.
pub fn save_found(
    library: &mut Library,
    accepted: &[Accepted],
    snapshot: bool,
) -> parallax_library::Result<Vec<Book>> {
    if snapshot && !accepted.is_empty() {
        library.snapshot(SnapshotOp::TuneUp, None)?;
    }
    save(library, accepted)
}
