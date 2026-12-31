//! Counts what SQLite is asked to do, for tests that guard against work which
//! grows with the library. Only built for tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::trace::{TraceEvent, TraceEventCodes};

use crate::{Library, Result};

#[derive(Default)]
pub struct QueryCount {
    statements: AtomicUsize,
    rows: AtomicUsize,
}

impl QueryCount {
    /// Statements run since counting began.
    pub fn statements(&self) -> usize {
        self.statements.load(Ordering::Relaxed)
    }

    /// Rows those statements returned.
    pub fn rows(&self) -> usize {
        self.rows.load(Ordering::Relaxed)
    }
}

impl Library {
    /// Starts counting this library's queries from zero.
    pub fn count_queries(&mut self) -> Result<Arc<QueryCount>> {
        let count = Arc::new(QueryCount::default());
        let seen = Arc::clone(&count);
        self.conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_ROW,
            Some(move |event: TraceEvent<'_>| {
                let counter = match event {
                    TraceEvent::Row(_) => &seen.rows,
                    _ => &seen.statements,
                };
                counter.fetch_add(1, Ordering::Relaxed);
            }),
        )?;
        Ok(count)
    }

    /// Adds rows to `books` for books with no files, to have many quickly.
    pub fn add_placeholder_books(&self, count: usize) -> Result<()> {
        for i in 0..count {
            self.conn.execute(
                "INSERT INTO books (title, authors, file_hash, file_size, original_name,
                                    added_at, modified_at)
                 VALUES (?1, '[]', ?1, 1, ?1, '', '')",
                [format!("book-{i}")],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::Library;

    pub fn with_books(count: usize) -> (tempfile::TempDir, Library) {
        let dir = tempfile::TempDir::new().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.add_placeholder_books(count).unwrap();
        (dir, lib)
    }
}
