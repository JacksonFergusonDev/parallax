//! What a list of books shows beside each one, read in one pass rather than
//! with a few queries per book, which gets slow with thousands of books.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::stores::reading_from_row;
use crate::{Book, Library, Reading, Result};

/// A book with its cover thumbnail, latest reading state and note count.
#[derive(Debug, Clone)]
pub struct ListedBook {
    pub book: Book,
    pub cover: Option<PathBuf>,
    /// Progress last seen on a device; see [`Library::reading`].
    pub reading: Option<Reading>,
    /// Highlights and notes; see [`Library::annotation_count`].
    pub annotations: usize,
}

impl Library {
    /// The most recently read state of every book that has one, as
    /// [`Library::reading`] gives it for one.
    pub fn latest_readings(&self) -> Result<HashMap<i64, Reading>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_serial, status, percent, last_read, time_spent, seen_at, chapter, book_id
             FROM reading ORDER BY book_id, coalesce(last_read, '') DESC, seen_at DESC",
        )?;
        let mut latest = HashMap::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if let std::collections::hash_map::Entry::Vacant(entry) = latest.entry(row.get(7)?) {
                entry.insert(reading_from_row(row)?);
            }
        }
        Ok(latest)
    }

    /// Adds covers, reading states and note counts to `books`, with a fixed
    /// number of queries however many there are.
    pub fn listed(&self, books: Vec<Book>) -> Result<Vec<ListedBook>> {
        let mut readings = self.latest_readings()?;
        let annotations = self.annotation_counts()?;
        Ok(books
            .into_iter()
            .map(|book| ListedBook {
                cover: self.cover_file(book.id),
                reading: readings.remove(&book.id),
                annotations: annotations.get(&book.id).copied().unwrap_or(0),
                book,
            })
            .collect())
    }
}
