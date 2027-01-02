//! Filling in, as the library opens, what older versions didn't record.

use std::path::PathBuf;

use parallax_epub::{Epub, Extent};
use parallax_types::BookId;
use rayon::prelude::*;
use rusqlite::params;

use crate::Library;
use crate::book::json;

impl Library {
    /// Reads contributors for books imported before they were tracked. Best
    /// effort: a book whose EPUB can't be read stays unknown (and untouched).
    pub(crate) fn backfill_contributors(&self) {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id FROM books WHERE contributors IS NULL AND format = 'epub'")
        else {
            return;
        };
        let ids: Vec<BookId> = stmt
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
    pub(crate) fn backfill_extents(&self) {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id FROM books WHERE words IS NULL AND format = 'epub'")
        else {
            return;
        };
        let books: Vec<(BookId, PathBuf)> = stmt
            .query_map([], |r| r.get(0))
            .map_or_default(|rows| rows.flatten().collect::<Vec<BookId>>())
            .into_iter()
            .map(|id| (id, self.book_file(id)))
            .collect();
        let measured: Vec<(BookId, Option<String>, Extent)> = books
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
}
