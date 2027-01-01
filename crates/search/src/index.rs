//! The index file: `search.sqlite` in the library folder. It holds nothing
//! that can't be read from the books again, so anything wrong with it (absent,
//! damaged, or written by an older version) is met by making a new one. One
//! written by a newer version is left alone.
//!
//! It's only made while searching inside books is turned on for the library
//! (see [`crate::SETTING`]), except for one made somewhere else for a single
//! run.
//!
//! It keeps no copy of the text: the FTS5 table is contentless and holds only
//! the words, and snippets are cut from the book itself when a result is shown,
//! which keeps the index about half the size.
//!
//! Passages are numbered one after another, a book's in one run, which keeps
//! the index small. A section's id is the row id of its first passage, so a
//! passage is block `row - id` of the last section at or before it. Numbers
//! are never used again: `next_row` only goes up, and is read and moved in the
//! transaction that stores the book, so two writers can't share a run.
//!
//! The app and the CLI may use one library at once. Writes are SQLite
//! transactions, one book each. `search.lock` is held shared while the file is
//! in use and exclusively to replace or delete it, so it is never removed under
//! another process. Only the holder of `search.indexing.lock` reads books into
//! it, so two processes don't both do the same work.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use parallax_epub::TextSection;
use parallax_library::{BookId, FileHash, OnOff, setting_at};
use rusqlite::{Connection, ErrorCode, OptionalExtension, TransactionBehavior, params};

use crate::{Error, ON_BY_DEFAULT, Result, SETTING, words};

pub(crate) const FILE: &str = "search.sqlite";
const LOCK: &str = "search.lock";
const INDEXING_LOCK: &str = "search.indexing.lock";
const SIDE_FILES: [&str; 4] = ["", "-wal", "-shm", "-journal"];
/// Change this when what is stored changes, or how [`parallax_epub::text`]
/// splits a book into blocks; older indexes are then rebuilt.
pub(crate) const VERSION: i64 = 3;
const BUSY: Duration = Duration::from_secs(30);

pub(crate) const OK: i64 = 0;
/// The book couldn't be read; it isn't tried again until its file changes.
pub(crate) const FAILED: i64 = 1;
/// Its file couldn't be had just then; tried again after a while.
pub(crate) const UNAVAILABLE: i64 = 2;
/// Being read. Found later, it means reading it stopped the program.
pub(crate) const READING: i64 = 3;

const SCHEMA: &str = "
    PRAGMA auto_vacuum = INCREMENTAL;
    PRAGMA journal_mode = WAL;
    CREATE TABLE books (
        book_id       INTEGER PRIMARY KEY,
        hash          TEXT NOT NULL,
        state         INTEGER NOT NULL,
        -- Times reading it has been started and not finished.
        tries         INTEGER NOT NULL,
        -- When it was last tried, in seconds since 1970.
        tried         INTEGER NOT NULL,
        first_row     INTEGER,
        last_row      INTEGER
    );
    CREATE TABLE sections (
        -- The row id of its first block.
        id    INTEGER PRIMARY KEY,
        href  TEXT NOT NULL,
        title TEXT,
        start REAL NOT NULL,
        span  REAL NOT NULL
    );
    CREATE TABLE next_row (row INTEGER NOT NULL);
    INSERT INTO next_row VALUES (1);
    CREATE VIRTUAL TABLE passages USING fts5(
        words,
        content = '',
        contentless_delete = 1,
        tokenize = \"unicode61 remove_diacritics 0 categories 'L* M* N* Co'\"
    );
";

/// Whether an error means the file itself is no good.
fn is_damage(error: &Error) -> bool {
    match error {
        Error::Damaged | Error::Sqlite(rusqlite::Error::InvalidColumnType(..)) => true,
        Error::Sqlite(rusqlite::Error::SqliteFailure(e, message)) => {
            matches!(e.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
                || message
                    .as_deref()
                    .is_some_and(|m| m.starts_with("no such table"))
        }
        _ => false,
    }
}

pub(crate) struct Store {
    /// The library's folder.
    root: PathBuf,
    /// Where the index is: the library's folder, or one for a single run.
    dir: PathBuf,
}

/// A connection and the lock that keeps its file in place. Fields are dropped
/// in the order written, so the connection closes while the lock is held.
struct Held<C, L> {
    conn: C,
    _lock: L,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self {
            dir: root.clone(),
            root,
        }
    }

    pub fn temporary(root: PathBuf, dir: PathBuf) -> Self {
        Self { root, dir }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether the index may be used: the setting, for the library's own.
    pub fn allowed(&self) -> Result<bool> {
        if self.dir != self.root {
            return Ok(true);
        }
        let saved = setting_at(&self.root, SETTING)?;
        Ok(saved.map_or(ON_BY_DEFAULT, |v| OnOff::parse(&v) == Some(OnOff::On)))
    }

    fn lock_file(&self, name: &str) -> Result<File> {
        let path = self.dir.join(name);
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|source| Error::Io { path, source })
    }

    fn lock(&self, exclusive: bool) -> Result<File> {
        let file = self.lock_file(LOCK)?;
        if exclusive {
            file.lock()
        } else {
            file.lock_shared()
        }
        .map_err(|source| Error::Io {
            path: self.dir.join(LOCK),
            source,
        })?;
        Ok(file)
    }

    /// The lock on reading books into the index, or `None` while another
    /// process or thread has it.
    pub fn indexing(&self) -> Result<Option<File>> {
        let file = self.lock_file(INDEXING_LOCK)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(source)) => Err(Error::Io {
                path: self.dir.join(INDEXING_LOCK),
                source,
            }),
        }
    }

    /// Bytes the index takes on disk.
    pub fn size(&self) -> u64 {
        SIDE_FILES
            .iter()
            .filter_map(|suffix| fs::metadata(self.dir.join(format!("{FILE}{suffix}"))).ok())
            .map(|m| m.len())
            .sum()
    }

    /// The index if there's a good one, else `None`.
    fn open(&self) -> Result<Option<Connection>> {
        let path = self.dir.join(FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let check = || -> Result<Option<Connection>> {
            let conn = Connection::open(&path)?;
            conn.busy_timeout(BUSY)?;
            let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version > VERSION {
                return Err(Error::Newer);
            }
            if version != VERSION {
                return Ok(None);
            }
            conn.pragma_update(None, "synchronous", "NORMAL")?;
            // Keeps the log from holding on to disk space after a big write.
            conn.pragma_update(None, "journal_size_limit", 4 << 20)?;
            for table in ["books", "sections", "passages", "next_row"] {
                conn.prepare(&format!("SELECT rowid FROM {table} LIMIT 0"))?;
            }
            Ok(Some(conn))
        };
        match check() {
            // A missing table is an ordinary SQLite error, so say so here.
            Err(Error::Sqlite(e)) if e.sqlite_error_code() == Some(ErrorCode::Unknown) => Ok(None),
            Err(e) if is_damage(&e) => Ok(None),
            other => other,
        }
    }

    fn remove_files(&self) -> Result<()> {
        for suffix in SIDE_FILES {
            let path = self.dir.join(format!("{FILE}{suffix}"));
            match fs::remove_file(&path) {
                Err(source) if source.kind() != io::ErrorKind::NotFound => {
                    return Err(Error::Io { path, source });
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Removes the index once nothing is using it.
    pub fn delete(&self) -> Result<()> {
        if self.size() == 0 {
            return Ok(());
        }
        let _lock = self.lock(true)?;
        self.remove_files()
    }

    fn create(&self) -> Result<()> {
        // Asked under the exclusive lock, so it can't be made again just
        // after being turned off and deleted.
        if !self.allowed()? {
            return Err(Error::Off);
        }
        self.remove_files()?;
        let conn = Connection::open(self.dir.join(FILE))?;
        conn.execute_batch(SCHEMA)?;
        // Last, so a half-made file is never taken for a good one.
        conn.pragma_update(None, "user_version", VERSION)?;
        Ok(())
    }

    fn connect(&self) -> Result<Held<Connection, File>> {
        {
            let lock = self.lock(false)?;
            if let Some(conn) = self.open()? {
                return Ok(Held { conn, _lock: lock });
            }
        }
        {
            let _lock = self.lock(true)?;
            // Another process may have made it while we waited.
            if self.open()?.is_none() {
                self.create()?;
            }
        }
        let lock = self.lock(false)?;
        let conn = self.open()?.ok_or(Error::Damaged)?;
        Ok(Held { conn, _lock: lock })
    }

    /// Replaces an index that opened but turned out to be damaged.
    fn rebuild(&self) -> Result<()> {
        let _lock = self.lock(true)?;
        self.create()
    }

    /// Runs `work` against the index, again on a new one if the old one proves
    /// damaged.
    pub fn with<T>(&self, mut work: impl FnMut(&mut Connection) -> Result<T>) -> Result<T> {
        {
            let mut held = self.connect()?;
            match work(&mut held.conn) {
                Err(e) if is_damage(&e) => {}
                other => return other,
            }
        }
        self.rebuild()?;
        let mut held = self.connect()?;
        work(&mut held.conn)
    }
}

fn delete_book(conn: &Connection, id: BookId) -> Result<()> {
    let rows: Option<(i64, i64)> = conn
        .query_row(
            "SELECT first_row, last_row FROM books
             WHERE book_id = ?1 AND first_row IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((first, last)) = rows {
        conn.execute(
            "DELETE FROM passages WHERE rowid BETWEEN ?1 AND ?2",
            params![first, last],
        )?;
        conn.execute(
            "DELETE FROM sections WHERE id BETWEEN ?1 AND ?2",
            params![first, last],
        )?;
    }
    conn.execute("DELETE FROM books WHERE book_id = ?1", [id])?;
    Ok(())
}

pub(crate) fn remove(conn: &mut Connection, ids: &[BookId]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for &id in ids {
        delete_book(&tx, id)?;
    }
    tx.commit()?;
    // Each step frees one page, so take every one.
    let mut vacuum = conn.prepare("PRAGMA incremental_vacuum")?;
    let mut steps = vacuum.query([])?;
    while steps.next()?.is_some() {}
    Ok(())
}

/// A section ready to store, its words split out so the write is short.
pub(crate) struct Prepared {
    href: String,
    title: Option<String>,
    size: u64,
    linear: bool,
    words: Vec<String>,
}

/// Turns a document's text into words, which take the place of its blocks, so
/// a whole book's text is never held twice.
pub(crate) fn prepare(section: TextSection) -> Prepared {
    Prepared {
        href: section.href,
        title: section.title,
        size: section.size,
        linear: section.linear,
        words: section
            .blocks
            .into_iter()
            .map(|b| words::indexed(&b))
            .collect(),
    }
}

/// Stores a book in place of whatever is held for its id.
pub(crate) fn add(
    conn: &mut Connection,
    id: BookId,
    hash: &FileHash,
    state: i64,
    tries: i64,
    sections: &[Prepared],
) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    delete_book(&tx, id)?;
    let first: i64 = tx.query_row("SELECT row FROM next_row", [], |r| r.get(0))?;
    let mut row = first;
    {
        let mut section = tx.prepare(
            "INSERT INTO sections (id, href, title, start, span) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut passage = tx.prepare("INSERT INTO passages (rowid, words) VALUES (?1, ?2)")?;
        // Readers measure a book by the size of its documents.
        let total: u64 = sections.iter().filter(|s| s.linear).map(|s| s.size).sum();
        let total = total.max(1) as f64;
        let mut before = 0u64;
        for s in sections {
            let start = before as f64 / total;
            let span = if s.linear {
                before += s.size;
                s.size as f64 / total
            } else {
                0.0
            };
            // Without blocks it has no row to take its id from.
            if s.words.is_empty() {
                continue;
            }
            section.execute(params![row, s.href, s.title, start, span])?;
            // A block without words keeps its number, so the rest keep theirs.
            for words in &s.words {
                if !words.is_empty() {
                    passage.execute(params![row, words])?;
                }
                row += 1;
            }
        }
    }
    tx.execute("UPDATE next_row SET row = ?1", [row])?;
    let rows = (row > first).then_some((first, row - 1));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    tx.execute(
        "INSERT INTO books (book_id, hash, state, tries, tried, first_row, last_row)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            hash,
            state,
            tries,
            now,
            rows.map(|r| r.0),
            rows.map(|r| r.1)
        ],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Dropped<'a>(&'a Mutex<Vec<&'static str>>, &'static str);

    impl Drop for Dropped<'_> {
        fn drop(&mut self) {
            self.0.lock().unwrap().push(self.1);
        }
    }

    #[test]
    fn a_connection_closes_before_its_lock_is_let_go() {
        let order = Mutex::new(Vec::new());
        drop(Held {
            conn: Dropped(&order, "connection"),
            _lock: Dropped(&order, "lock"),
        });
        assert_eq!(*order.lock().unwrap(), ["connection", "lock"]);
    }

    #[test]
    fn two_writers_never_share_a_run() {
        const BOOKS: i64 = 60;
        let root = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::temporary(root.path().into(), dir.path().into());
        store.with(|_| Ok(())).unwrap();
        std::thread::scope(|scope| {
            // As two processes would, each with its own connection.
            for writer in 0..2 {
                let store = &store;
                scope.spawn(move || {
                    for book in 0..BOOKS {
                        let sections = [Prepared {
                            href: "a.xhtml".into(),
                            title: None,
                            size: 1,
                            linear: true,
                            words: vec!["sea".into(), "tide".into()],
                        }];
                        store
                            .with(|conn| {
                                add(
                                    conn,
                                    BookId::new(writer * BOOKS + book),
                                    &"".into(),
                                    OK,
                                    0,
                                    &sections,
                                )
                            })
                            .unwrap();
                    }
                });
            }
        });
        let runs: Vec<(i64, i64)> = store
            .with(|conn| {
                let mut stmt =
                    conn.prepare("SELECT first_row, last_row FROM books ORDER BY first_row")?;
                let runs = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(runs.collect::<rusqlite::Result<_>>()?)
            })
            .unwrap();
        let expected: Vec<(i64, i64)> = (0..2 * BOOKS).map(|i| (2 * i + 1, 2 * i + 2)).collect();
        assert_eq!(runs, expected);
    }
}
