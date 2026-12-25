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
            let Ok(book) = row.get(7) else { continue };
            // A damaged row hides that book's reading, as reading it alone
            // does, rather than stopping the whole library from listing.
            latest
                .entry(book)
                .or_insert_with(|| reading_from_row(row).ok());
        }
        Ok(latest
            .into_iter()
            .filter_map(|(book, reading)| Some((book, reading?)))
            .collect())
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

/// Counts queries rather than timing them: a query per book is what made
/// large libraries slow.
#[cfg(test)]
mod tests {
    use parallax_epub::Metadata;

    use crate::query_count::tests::with_books;

    #[test]
    fn listing_takes_the_same_queries_however_many_books() {
        let run = |books: usize| {
            let (_dir, mut lib) = with_books(books);
            let all = lib.books().unwrap();
            let count = lib.count_queries().unwrap();
            assert_eq!(lib.listed(all).unwrap().len(), books);
            count.statements()
        };
        assert_eq!(run(1), 2);
        assert_eq!(run(50), 2);
    }

    /// Looking a book up reads none of the others once the index is built,
    /// which a scan of the library would.
    #[test]
    fn looking_up_reads_no_more_rows_in_a_larger_library() {
        let run = |books: usize| {
            let (_dir, mut lib) = with_books(books);
            let meta = Metadata {
                title: Some("Not there".to_owned()),
                ..Metadata::default()
            };
            // The first lookup builds the index.
            lib.find_similar_to(&meta).unwrap();
            let count = lib.count_queries().unwrap();
            for _ in 0..10 {
                assert_eq!(lib.find_similar_to(&meta).unwrap(), None);
            }
            (count.statements(), count.rows())
        };
        let few = run(1);
        // The database's version, each time.
        assert_eq!(few.1, 10);
        assert_eq!(run(50), few);
    }

    #[test]
    fn a_damaged_reading_row_only_hides_that_books_reading() {
        let (_dir, lib) = with_books(2);
        for book in [1, 2] {
            lib.conn
                .execute(
                    "INSERT INTO reading (book_id, device_serial, status, percent, seen_at)
                     VALUES (?1, 's', 'reading', 40, '2026-01-01')",
                    [book],
                )
                .unwrap();
        }
        lib.conn
            .execute("UPDATE reading SET seen_at = x'ff' WHERE book_id = 1", [])
            .unwrap();
        let listed = lib.listed(lib.books().unwrap()).unwrap();
        for entry in &listed {
            assert_eq!(entry.reading, lib.reading(entry.book.id).ok().flatten());
        }
        assert_eq!(listed.iter().filter(|b| b.reading.is_some()).count(), 1);
    }
}
