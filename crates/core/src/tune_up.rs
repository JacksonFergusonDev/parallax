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
use parallax_library::{Book, BookFiles, Format, Library};
use rayon::prelude::*;
use serde::Serialize;

use crate::enhance::{Accepted, save};
use crate::genres;

/// What can be put right in one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BookRepairs {
    pub book_id: i64,
    #[serde(flatten)]
    pub counts: RepairCounts,
}

/// Which of `books`, whose files are `files`, have something to repair. Needs
/// no library, so a caller can let go of it while the files are read.
pub fn repairable(books: &[Book], files: &[BookFiles]) -> Vec<BookRepairs> {
    books
        .par_iter()
        .zip(files)
        .filter(|(book, _)| book.format == Format::Epub && !book.repaired)
        .filter_map(|(book, files)| {
            let counts = repairs(&files.book).ok()?.counts;
            (counts.fixable() > 0).then_some(BookRepairs {
                book_id: book.id,
                counts,
            })
        })
        .collect()
}

/// Repairs books found by [`repairable`]; returns them updated.
pub fn repair(library: &mut Library, ids: &[i64]) -> parallax_library::Result<Vec<Book>> {
    if !ids.is_empty() {
        let count = ids.len();
        let books = if count == 1 { "book" } else { "books" };
        library.snapshot("repair", Some(&format!("{count} {books}")))?;
    }
    ids.iter()
        .map(|&id| library.set_repaired(id, true))
        .collect()
}

/// What tuning up fixed before looking anything up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Started {
    pub repaired: usize,
    /// Books whose genres got their standard names.
    pub retagged: usize,
}

/// Saves a snapshot, then repairs the `repairable` books and tidies genres
/// that are only spelled differently.
pub fn start(library: &mut Library, repairable: &[BookRepairs]) -> Result<Started, String> {
    let plan = genres::plan(library, None)?;
    let renames: HashMap<&str, &str> = plan
        .tags
        .iter()
        .filter(|t| t.exact)
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
    let run = |library: &mut Library| {
        if repairable.is_empty() && renames.is_empty() {
            return Ok(Started::default());
        }
        library.snapshot("tune_up", None)?;
        for book in repairable {
            library.set_repaired(book.book_id, true)?;
        }
        Ok(Started {
            repaired: repairable.len(),
            retagged: genres::rename_tags(library, &renames)?,
        })
    };
    run(library).map_err(|e: parallax_library::Error| e.to_string())
}

/// Saves metadata found while tuning up. Pass `snapshot = true` when
/// [`start`] changed nothing and this is the first batch that writes.
pub fn save_found(
    library: &mut Library,
    accepted: &[Accepted],
    snapshot: bool,
) -> parallax_library::Result<Vec<Book>> {
    if snapshot && !accepted.is_empty() {
        library.snapshot("tune_up", None)?;
    }
    save(library, accepted)
}
