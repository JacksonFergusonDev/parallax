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

/// Counts statements rather than timing them: a query per book is what made
/// large libraries slow.
#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use parallax_epub::Metadata;
    use rusqlite::trace::{TraceEvent, TraceEventCodes};

    use crate::Library;

    fn statements(lib: &mut Library, work: impl FnOnce(&Library)) -> usize {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        lib.conn
            .trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT,
                Some(move |_: TraceEvent<'_>| {
                    seen.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .unwrap();
        work(lib);
        lib.conn
            .trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>)
            .unwrap();
        count.load(Ordering::Relaxed)
    }

    fn with_books(count: usize) -> (tempfile::TempDir, Library) {
        let dir = tempfile::TempDir::new().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        for i in 0..count {
            lib.conn
                .execute(
                    "INSERT INTO books (title, authors, file_hash, file_size, original_name,
                                        added_at, modified_at)
                     VALUES (?1, '[]', ?1, 1, ?1, '', '')",
                    [format!("book-{i}")],
                )
                .unwrap();
        }
        (dir, lib)
    }

    #[test]
    fn listing_and_looking_up_take_the_same_queries_however_many_books() {
        let run = |books: usize| {
            let (_dir, mut lib) = with_books(books);
            let all = lib.books().unwrap();
            let listing = statements(&mut lib, |lib| {
                assert_eq!(lib.listed(all).unwrap().len(), books);
            });
            let meta = Metadata {
                title: Some("Not there".to_owned()),
                ..Metadata::default()
            };
            // The first lookup builds the index.
            lib.find_similar_to(&meta).unwrap();
            let lookups = statements(&mut lib, |lib| {
                for _ in 0..10 {
                    assert_eq!(lib.find_similar_to(&meta).unwrap(), None);
                }
            });
            (listing, lookups)
        };
        let few = run(1);
        assert_eq!(few.0, 2);
        assert_eq!(run(50), few);
    }
}
