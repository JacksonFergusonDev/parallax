//! The index file: `search.sqlite` in the library folder. It holds nothing
//! that can't be read from the books again, so anything wrong with it (absent,
//! damaged, or written by another version) is met by making a new one.
//!
//! Each section's text is kept once, compressed, to cut snippets from; the
//! FTS5 table is contentless and holds only the words. A passage's row id is
//! its section's id and its block number, so no third table is needed.
//!
//! The app and the CLI may use one library at once. Writes are SQLite
//! transactions, one book each. `search.lock` is held shared while the file is
//! in use and exclusively to replace it, so it is never deleted under another
//! process.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use parallax_epub::TextSection;
use rusqlite::{Connection, ErrorCode, OptionalExtension, TransactionBehavior, params};

use crate::{Error, Result, words};

pub(crate) const FILE: &str = "search.sqlite";
const LOCK: &str = "search.lock";
/// Change this when what is stored changes; older indexes are then rebuilt.
pub(crate) const VERSION: i64 = 1;
/// Row ids are `section * SPAN + block`.
pub(crate) const SPAN: i64 = 1 << 16;
const BLOCKS: usize = 1 << 16;
const BUSY: Duration = Duration::from_secs(30);

pub(crate) const OK: i64 = 0;
/// The book couldn't be read; it isn't tried again until its file changes.
pub(crate) const FAILED: i64 = 1;

const SCHEMA: &str = "
    PRAGMA auto_vacuum = INCREMENTAL;
    PRAGMA journal_mode = WAL;
    CREATE TABLE books (
        book_id       INTEGER PRIMARY KEY,
        hash          TEXT NOT NULL,
        state         INTEGER NOT NULL,
        first_section INTEGER,
        last_section  INTEGER
    );
    CREATE TABLE sections (
        id    INTEGER PRIMARY KEY,
        href  TEXT NOT NULL,
        title TEXT,
        start REAL NOT NULL,
        span  REAL NOT NULL,
        text  BLOB NOT NULL
    );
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
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn lock_file(&self) -> Result<File> {
        let path = self.root.join(LOCK);
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|source| Error::Io { path, source })
    }

    fn lock(&self, exclusive: bool) -> Result<File> {
        let file = self.lock_file()?;
        if exclusive {
            file.lock()
        } else {
            file.lock_shared()
        }
        .map_err(|source| Error::Io {
            path: self.root.join(LOCK),
            source,
        })?;
        Ok(file)
    }

    /// The index if there's a good one, else `None`.
    fn open(&self) -> Result<Option<Connection>> {
        let path = self.root.join(FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let check = || -> Result<Option<Connection>> {
            let conn = Connection::open(&path)?;
            conn.busy_timeout(BUSY)?;
            let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version != VERSION {
                return Ok(None);
            }
            conn.pragma_update(None, "synchronous", "NORMAL")?;
            for table in ["books", "sections", "passages"] {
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

    fn delete(&self) -> Result<()> {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = self.root.join(format!("{FILE}{suffix}"));
            match fs::remove_file(&path) {
                Err(source) if source.kind() != io::ErrorKind::NotFound => {
                    return Err(Error::Io { path, source });
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn create(&self) -> Result<()> {
        self.delete()?;
        let conn = Connection::open(self.root.join(FILE))?;
        conn.execute_batch(SCHEMA)?;
        // Last, so a half-made file is never taken for a good one.
        conn.pragma_update(None, "user_version", VERSION)?;
        Ok(())
    }

    /// A connection to a good index, making one if need be, and the lock that
    /// keeps the file in place while it's used.
    fn connect(&self) -> Result<(Connection, File)> {
        {
            let lock = self.lock(false)?;
            if let Some(conn) = self.open()? {
                return Ok((conn, lock));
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
        Ok((conn, lock))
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
            let (mut conn, _lock) = self.connect()?;
            match work(&mut conn) {
                Err(e) if is_damage(&e) => {}
                other => return other,
            }
        }
        self.rebuild()?;
        let (mut conn, _lock) = self.connect()?;
        work(&mut conn)
    }
}

fn delete_book(conn: &Connection, id: i64) -> Result<()> {
    let sections: Option<(i64, i64)> = conn
        .query_row(
            "SELECT first_section, last_section FROM books
             WHERE book_id = ?1 AND first_section IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((first, last)) = sections {
        conn.execute(
            "DELETE FROM passages WHERE rowid BETWEEN ?1 AND ?2",
            params![first * SPAN, last * SPAN + SPAN - 1],
        )?;
        conn.execute(
            "DELETE FROM sections WHERE id BETWEEN ?1 AND ?2",
            params![first, last],
        )?;
    }
    conn.execute("DELETE FROM books WHERE book_id = ?1", [id])?;
    Ok(())
}

pub(crate) fn remove(conn: &mut Connection, ids: &[i64]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for &id in ids {
        delete_book(&tx, id)?;
    }
    tx.commit()?;
    conn.execute_batch("PRAGMA incremental_vacuum")?;
    Ok(())
}

/// A section ready to store: its text compressed and its words split out, so
/// the write itself is short.
pub(crate) struct Prepared {
    href: String,
    title: Option<String>,
    start: f64,
    span: f64,
    text: Vec<u8>,
    words: Vec<String>,
}

pub(crate) fn prepare(sections: Vec<TextSection>) -> Result<Vec<Prepared>> {
    // Readers measure a book by the size of its documents.
    let total: u64 = sections.iter().filter(|s| s.linear).map(|s| s.size).sum();
    let total = total.max(1) as f64;
    let mut before = 0u64;
    let mut out = Vec::new();
    for section in sections {
        let start = before as f64 / total;
        let span = if section.linear {
            before += section.size;
            section.size as f64 / total
        } else {
            0.0
        };
        let chunks: Vec<&[String]> = section.blocks.chunks(BLOCKS).collect();
        let n = chunks.len().max(1) as f64;
        for (i, blocks) in chunks.into_iter().enumerate() {
            let text = zstd::bulk::compress(blocks.join("\n").as_bytes(), 6).map_err(|source| {
                Error::Io {
                    path: FILE.into(),
                    source,
                }
            })?;
            out.push(Prepared {
                href: section.href.clone(),
                title: section.title.clone(),
                start: start + span * i as f64 / n,
                span: span / n,
                text,
                words: blocks.iter().map(|b| words::indexed(b)).collect(),
            });
        }
    }
    Ok(out)
}

/// Stores a book, unless another process already has this copy of it.
pub(crate) fn add(
    conn: &mut Connection,
    id: i64,
    hash: &str,
    state: i64,
    sections: &[Prepared],
) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let present: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM books WHERE book_id = ?1 AND hash = ?2)",
        params![id, hash],
        |r| r.get(0),
    )?;
    if present {
        return Ok(());
    }
    delete_book(&tx, id)?;
    let mut first = None;
    let mut last = None;
    {
        let mut section = tx.prepare(
            "INSERT INTO sections (href, title, start, span, text) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut passage = tx.prepare("INSERT INTO passages (rowid, words) VALUES (?1, ?2)")?;
        for s in sections {
            let row = section.insert(params![s.href, s.title, s.start, s.span, s.text])?;
            first.get_or_insert(row);
            last = Some(row);
            for (block, words) in (0i64..).zip(&s.words) {
                if !words.is_empty() {
                    passage.execute(params![row * SPAN + block, words])?;
                }
            }
        }
    }
    tx.execute(
        "INSERT INTO books (book_id, hash, state, first_section, last_section)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, hash, state, first, last],
    )?;
    tx.commit()?;
    Ok(())
}
