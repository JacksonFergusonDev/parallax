//! Finding a book the library probably already has. Importing many files asks
//! this once or twice per file, so the answer comes from an index in memory
//! rather than by reading every book each time.
//!
//! Temporary triggers note which rows this connection changed, so the index
//! only rereads those. A change by another connection (the CLI beside the app)
//! moves `data_version`, and the index is built again.

use std::collections::{HashMap, HashSet};

use parallax_epub::{Identifier, Metadata};
use parallax_types::{BookCode, BookId};
use rusqlite::{OptionalExtension, Row, params};

use crate::book::code_in;
use crate::{Book, Library, Result, normalize_authors};

const WATCH: &str = "
    CREATE TEMP TABLE IF NOT EXISTS similar_stale (id INTEGER PRIMARY KEY);
    CREATE TEMP TRIGGER IF NOT EXISTS similar_insert AFTER INSERT ON main.books
        BEGIN INSERT OR IGNORE INTO similar_stale VALUES (new.id); END;
    CREATE TEMP TRIGGER IF NOT EXISTS similar_update
        AFTER UPDATE OF id, title, authors, identifiers ON main.books
        BEGIN INSERT OR IGNORE INTO similar_stale VALUES (old.id), (new.id); END;
    CREATE TEMP TRIGGER IF NOT EXISTS similar_delete AFTER DELETE ON main.books
        BEGIN INSERT OR IGNORE INTO similar_stale VALUES (old.id); END;";

/// What matching needs of one book.
struct Entry {
    /// The title as the library orders it (`COLLATE NOCASE`).
    order: String,
    code: Option<BookCode>,
    key: String,
}

#[derive(Default)]
pub(crate) struct SimilarIndex {
    data_version: i64,
    books: HashMap<BookId, Entry>,
    by_code: HashMap<BookCode, HashSet<BookId>>,
    by_key: HashMap<String, HashSet<BookId>>,
}

impl SimilarIndex {
    fn remove(&mut self, id: BookId) {
        let Some(old) = self.books.remove(&id) else {
            return;
        };
        if let Some(ids) = old.code.and_then(|code| self.by_code.get_mut(&code)) {
            ids.remove(&id);
        }
        if let Some(ids) = self.by_key.get_mut(&old.key) {
            ids.remove(&id);
        }
    }

    fn insert(&mut self, row: &Row) -> rusqlite::Result<()> {
        let id: BookId = row.get(0)?;
        let title: String = row.get(1)?;
        let authors: Vec<String> =
            serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default();
        let identifiers: Vec<Identifier> =
            serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default();
        let entry = Entry {
            order: title.to_ascii_lowercase(),
            code: code_in(&identifiers),
            key: similarity_key(&title, &authors),
        };
        self.remove(id);
        if let Some(code) = &entry.code {
            self.by_code.entry(code.clone()).or_default().insert(id);
        }
        self.by_key.entry(entry.key.clone()).or_default().insert(id);
        self.books.insert(id, entry);
        Ok(())
    }

    /// The first match in the library's order, as a scan of it would find.
    fn first(&self, code: Option<&BookCode>, key: &str, exclude: Option<BookId>) -> Option<BookId> {
        code.and_then(|code| self.by_code.get(code))
            .into_iter()
            .chain(self.by_key.get(key))
            .flatten()
            .copied()
            .filter(|&id| Some(id) != exclude)
            .min_by_key(|id| (self.books.get(id).map(|b| b.order.as_str()), *id))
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

const COLUMNS: &str = "SELECT id, title, authors, identifiers FROM books";

impl Library {
    /// A different book that is probably the same work: same ISBN or barcode, or same
    /// title and first author ignoring case and punctuation.
    pub(crate) fn find_similar(&self, book: &Book) -> Result<Option<BookId>> {
        self.find_matching(
            &book.title,
            &book.authors,
            book.code().as_ref(),
            Some(book.id),
        )
    }

    /// Whether book `id` has the title and first author of an EPUB's metadata,
    /// ignoring case and punctuation.
    pub fn is_same_work(&self, id: BookId, meta: &Metadata) -> bool {
        let title = meta.title.as_deref().unwrap_or_default();
        let key = similarity_key(title, &normalize_authors(&meta.authors));
        self.book(id).is_ok_and(|book| {
            // You can type several authors as one, or a surname first.
            similarity_key(&book.title, &normalize_authors(&book.authors)) == key
        })
    }

    /// A library book with the same ISBN or barcode, or the same title and first
    /// author, as an EPUB's metadata.
    pub fn find_similar_to(&self, meta: &Metadata) -> Result<Option<BookId>> {
        let code = code_in(&meta.identifiers);
        let title = meta.title.as_deref().unwrap_or_default();
        self.find_matching(
            title,
            &normalize_authors(&meta.authors),
            code.as_ref(),
            None,
        )
    }

    /// Another book with this code, or this title and first author.
    fn find_matching(
        &self,
        title: &str,
        authors: &[String],
        code: Option<&BookCode>,
        exclude: Option<BookId>,
    ) -> Result<Option<BookId>> {
        let version: i64 = self
            .conn
            .pragma_query_value(None, "data_version", |r| r.get(0))?;
        // Inside a transaction the rows may yet be rolled back, taking the
        // triggers' notes with them, so nothing learned from them is kept.
        if !self.conn.is_autocommit() {
            self.similar.take();
            let index = self.build_similar(version)?;
            return Ok(index.first(code, &similarity_key(title, authors), exclude));
        }
        let mut cached = self.similar.borrow_mut();
        // Taken out while it's brought up to date, so a failure rebuilds it.
        let index = match cached.take() {
            Some(mut index) if index.data_version == version => {
                self.reread_stale(&mut index)?;
                index
            }
            _ => self.build_similar(version)?,
        };
        let found = index.first(code, &similarity_key(title, authors), exclude);
        *cached = Some(index);
        Ok(found)
    }

    fn build_similar(&self, data_version: i64) -> Result<SimilarIndex> {
        self.conn.execute_batch(WATCH)?;
        self.conn.execute("DELETE FROM similar_stale", [])?;
        let mut index = SimilarIndex {
            data_version,
            ..SimilarIndex::default()
        };
        let mut stmt = self.conn.prepare(COLUMNS)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            index.insert(row)?;
        }
        Ok(index)
    }

    fn reread_stale(&self, index: &mut SimilarIndex) -> Result<()> {
        let stale: Vec<BookId> = self
            .conn
            .prepare_cached("SELECT id FROM similar_stale")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if stale.is_empty() {
            return Ok(());
        }
        let mut one = self.conn.prepare(&format!("{COLUMNS} WHERE id = ?1"))?;
        for id in stale {
            if one
                .query_row(params![id], |row| index.insert(row))
                .optional()?
                .is_none()
            {
                index.remove(id);
            }
        }
        self.conn.execute("DELETE FROM similar_stale", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use parallax_epub::Metadata;
    use parallax_types::BookId;

    use crate::query_count::tests::with_books;
    use crate::{Library, SnapshotOp};

    fn find(lib: &Library, title: &str) -> Option<BookId> {
        lib.find_similar_to(&Metadata {
            title: Some(title.to_owned()),
            ..Metadata::default()
        })
        .unwrap()
    }

    #[test]
    fn a_lookup_in_a_rolled_back_change_leaves_nothing_behind() {
        let (_dir, lib) = with_books(2);
        assert_eq!(find(&lib, "book-0"), Some(BookId::new(1)));
        let tx = lib.conn.unchecked_transaction().unwrap();
        tx.execute("UPDATE books SET title = 'Renamed' WHERE id = 1", [])
            .unwrap();
        assert_eq!(find(&lib, "Renamed"), Some(BookId::new(1)));
        tx.rollback().unwrap();
        assert_eq!(find(&lib, "Renamed"), None);
        assert_eq!(find(&lib, "book-0"), Some(BookId::new(1)));
    }

    #[test]
    fn a_restore_that_fails_partway_forgets_the_old_index() {
        let (_dir, mut lib) = with_books(1);
        let snapshot = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        // An old version number on a current database: migrating it fails,
        // after the rows have been put back.
        rusqlite::Connection::open(&snapshot)
            .unwrap()
            .pragma_update(None, "user_version", 1)
            .unwrap();
        lib.conn
            .execute(
                "INSERT INTO books (title, authors, file_hash, file_size, original_name,
                                    added_at, modified_at)
                 VALUES ('Later', '[]', 'later', 1, 'later', '', '')",
                [],
            )
            .unwrap();
        assert_eq!(find(&lib, "Later"), Some(BookId::new(2)));
        let name = snapshot.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(lib.restore_snapshot(&name).is_err());
        assert_eq!(find(&lib, "Later"), None);
    }
}
