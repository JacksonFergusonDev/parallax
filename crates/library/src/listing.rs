//! What a list of books shows beside each one, read in one pass rather than
//! with a few queries per book, which gets slow with thousands of books.

use std::collections::HashMap;
use std::path::PathBuf;

use parallax_epub::{Contributor, Identifier};
use parallax_types::{BookId, Timestamp};
use rusqlite::{OptionalExtension, Row};
use serde::Serialize;

use crate::stores::reading_from_row;
use crate::{Book, Direction, Error, Format, Kind, Library, MetadataOrigins, Reading, Result};

/// A book with its cover thumbnail, latest reading state and note count.
#[derive(Debug, Clone)]
pub struct ListedBook {
    pub book: Book,
    pub cover: Option<PathBuf>,
    /// Progress last seen on a device; see [`Library::reading`].
    pub reading: Option<Reading>,
    /// Highlights and notes; see [`Library::highlight_count`].
    pub annotations: usize,
}

/// The fields the library window needs to render, search, filter and sort
/// books, leaving long detail-only fields (descriptions, identifiers,
/// contributors, publisher, language, publication date, word count) out of the
/// bulk `library_list` payload until a book is selected.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct BookSummary {
    pub id: BookId,
    pub title: String,
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "MetadataOrigins::is_empty")]
    pub metadata_origins: MetadataOrigins,
    pub pages: Option<u64>,
    pub pages_estimated: bool,
    pub original_name: String,
    pub file_size: u64,
    pub format: Format,
    pub kind: Kind,
    pub direction: Direction,
    pub has_cover: bool,
    pub custom_cover: bool,
    pub cover_upscaled: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub repaired: bool,
    pub added_at: Timestamp,
    pub modified_at: Timestamp,
}

/// A summary row as sent by `library_list`: lightweight book fields plus its
/// cover thumbnail, latest reading state and note count.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ListedBookSummary {
    #[serde(flatten)]
    pub book: BookSummary,
    pub cover: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<Reading>,
    #[serde(skip_serializing_if = "is_zero")]
    pub annotations: usize,
}

/// Heavy and detail-only fields loaded on demand when a book's details panel
/// opens.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct BookDetail {
    pub contributors: Option<Vec<Contributor>>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub published: Option<String>,
    pub description: Option<String>,
    pub identifiers: Vec<Identifier>,
    #[serde(skip_serializing_if = "MetadataOrigins::is_empty")]
    pub metadata_origins: MetadataOrigins,
    pub words: Option<u64>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes a reference"
)]
const fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn summary_from_row(row: &Row) -> rusqlite::Result<BookSummary> {
    let list = |index: usize| -> rusqlite::Result<Vec<String>> {
        let raw: String = row.get(index)?;
        if raw == "[]" || raw.is_empty() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    };
    let origins_raw: String = row.get(6)?;
    let metadata_origins = if origins_raw == "{}" || origins_raw.is_empty() {
        MetadataOrigins::default()
    } else {
        serde_json::from_str(&origins_raw).unwrap_or_default()
    };
    Ok(BookSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        authors: list(2)?,
        series: row.get(3)?,
        series_index: row.get(4)?,
        tags: list(5)?,
        metadata_origins,
        pages: row.get(7)?,
        pages_estimated: row.get(8)?,
        original_name: row.get(9)?,
        file_size: row.get(10)?,
        format: row.get(11)?,
        kind: row.get(12)?,
        direction: row.get(13)?,
        has_cover: row.get(14)?,
        custom_cover: row.get(15)?,
        cover_upscaled: row.get(16)?,
        repaired: row.get(17)?,
        added_at: row.get(18)?,
        modified_at: row.get(19)?,
    })
}

fn detail_from_row(row: &Row) -> rusqlite::Result<BookDetail> {
    let origins_raw: String = row.get(6)?;
    let metadata_origins = if origins_raw == "{}" || origins_raw.is_empty() {
        MetadataOrigins::default()
    } else {
        serde_json::from_str(&origins_raw).unwrap_or_default()
    };
    Ok(BookDetail {
        contributors: row
            .get::<_, Option<String>>(0)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        language: row.get(1)?,
        publisher: row.get(2)?,
        published: row.get(3)?,
        description: row.get(4)?,
        identifiers: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or_default(),
        metadata_origins,
        words: row.get(7)?,
    })
}

impl Library {
    /// The most recently read state of every book that has one, as
    /// [`Library::reading`] gives it for one.
    pub fn latest_readings(&self) -> Result<HashMap<BookId, Reading>> {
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
        let annotations = self.highlight_counts()?;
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

    /// Lists every book with only the fields needed for grid cards, list rows,
    /// filtering, sorting and search, in three queries regardless of library
    /// size.
    pub fn list_summaries(&self) -> Result<Vec<ListedBookSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, authors, series, series_index, tags, metadata_origins,
                    pages, pages_estimated, original_name, file_size, format, kind,
                    direction, has_cover, custom_cover, cover_upscaled, repaired,
                    added_at, modified_at
             FROM books ORDER BY title COLLATE NOCASE, id",
        )?;
        let books: Vec<BookSummary> = stmt
            .query_map([], summary_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        let mut readings = self.latest_readings()?;
        let annotations = self.highlight_counts()?;
        Ok(books
            .into_iter()
            .map(|book| ListedBookSummary {
                cover: self.cover_file(book.id),
                reading: readings.remove(&book.id),
                annotations: annotations.get(&book.id).copied().unwrap_or(0),
                book,
            })
            .collect())
    }

    /// Reads the detail-only fields omitted from [`Library::list_summaries`]
    /// for one book.
    pub fn book_detail(&self, id: BookId) -> Result<BookDetail> {
        self.conn
            .query_row(
                "SELECT contributors, language, publisher, published, description,
                        identifiers, metadata_origins, words
                 FROM books WHERE id = ?1",
                [id],
                detail_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }
}

/// Counts queries rather than timing them: a query per book is what made
/// large libraries slow.
#[cfg(test)]
mod tests {
    use parallax_types::BookId;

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

    #[test]
    fn listing_summaries_takes_three_queries_and_omits_detail_fields() {
        let run = |books: usize| {
            let (_dir, mut lib) = with_books(books);
            let count = lib.count_queries().unwrap();
            let summaries = lib.list_summaries().unwrap();
            assert_eq!(summaries.len(), books);
            let json = serde_json::to_value(&summaries[0]).unwrap();
            let obj = json.as_object().unwrap();
            for omitted in [
                "description",
                "identifiers",
                "contributors",
                "language",
                "publisher",
                "published",
                "words",
            ] {
                assert!(!obj.contains_key(omitted), "summary should omit {omitted}");
            }
            count.statements()
        };
        assert_eq!(run(1), 3);
        assert_eq!(run(50), 3);
    }

    #[test]
    fn book_detail_returns_fields_omitted_from_summaries() {
        let (_dir, lib) = with_books(2);
        lib.conn
            .execute(
                "UPDATE books
                 SET description = '<p>Long synopsis</p>',
                     publisher = 'Press',
                     language = 'en',
                     published = '2020-05-01',
                     words = 95000,
                     identifiers = '[{\"scheme\":\"isbn\",\"value\":\"9780000000001\"}]',
                     contributors = '[{\"name\":\"Tr\",\"role\":\"trl\"}]'
                 WHERE id = 1",
                [],
            )
            .unwrap();
        let detail = lib.book_detail(BookId::new(1)).unwrap();
        assert_eq!(detail.description.as_deref(), Some("<p>Long synopsis</p>"));
        assert_eq!(detail.publisher.as_deref(), Some("Press"));
        assert_eq!(detail.language.as_deref(), Some("en"));
        assert_eq!(detail.published.as_deref(), Some("2020-05-01"));
        assert_eq!(detail.words, Some(95_000));
        assert_eq!(detail.identifiers.len(), 1);
        assert_eq!(detail.contributors.as_ref().map(Vec::len), Some(1));
        assert!(matches!(
            lib.book_detail(BookId::new(999)),
            Err(crate::Error::NotFound(id)) if id == BookId::new(999)
        ));
    }

    #[test]
    fn annotations_book_index_is_used_for_single_book_queries() {
        let (_dir, lib) = with_books(1);
        let plan: String = lib
            .conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT COUNT(*) FROM annotations WHERE book_id = 1",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(
            plan.contains("annotations_book"),
            "expected annotations_book index in query plan, got: {plan}"
        );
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
