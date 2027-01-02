//! Searching inside every book in the library.
//!
//! It's used only while turned on for a library ([`SETTING`]), as the index
//! takes room on disk. [`Search::sync`] brings the index up to date, one book
//! at a time, and [`Search::search`] answers from it. Only EPUBs have text: comics
//! are left out, and a book made of pictures or protected by DRM has nothing
//! to find.

mod excerpt;
mod index;
mod query;
mod words;

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parallax_library::{BookId, CatalogueEntry, FileHash, OnOff, catalogue, file_hash};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub use excerpt::Part;
use index::{FAILED, OK, READING, Store, UNAVAILABLE};
use query::Query;

/// The library setting that turns searching inside books on or off, an
/// [`OnOff`].
pub const SETTING: &str = "search_inside";
/// Whether it's on for a library that hasn't chosen. This is the only place
/// that says.
pub const ON_BY_DEFAULT: bool = false;
/// About what one novel adds to the index.
pub const BYTES_PER_BOOK: u64 = 330_000;
/// Room indexing always leaves free, so the library can still be written.
pub const SPACE_FLOOR: u64 = 1_000_000_000;
/// More matching passages than this are listed by number per book rather than
/// ranked, which costs far more than finding them.
const MAX_RANKED: usize = 20_000;
/// Times a book may stop the program while being read before it's left out.
const MAX_TRIES: i64 = 3;

/// What to save in [`SETTING`]; `None` for the default.
pub fn setting_value(on: bool) -> Option<&'static str> {
    let value = if on { OnOff::On } else { OnOff::Off };
    (on != ON_BY_DEFAULT).then_some(value.as_str())
}

/// The most books one page of results can hold.
pub const MAX_BOOKS: usize = 50;
/// The most passages of one book a single call returns.
pub const MAX_PASSAGES: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("search index error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error("the search index is damaged")]
    Damaged,
    #[error("searching inside books is turned off")]
    Off,
    #[error("the search index was made by a newer version of Parallax; update to use it")]
    Newer,
    #[error("the search was replaced by a newer one")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

/// How much of the library the index covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Status {
    /// Books with text to index, comics aside.
    pub books: usize,
    pub indexed: usize,
    /// Books that couldn't be read.
    pub failed: usize,
    /// Books whose files can't be had just now.
    pub unavailable: usize,
}

impl Status {
    /// Books still to be read into the index.
    pub fn pending(&self) -> usize {
        self.books
            .saturating_sub(self.indexed + self.failed + self.unavailable)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Synced {
    pub added: usize,
    pub removed: usize,
    pub failed: usize,
    pub unavailable: usize,
    /// Stopped early; the rest is done next time.
    pub cancelled: bool,
    /// Another process is reading books into the index, so this one didn't.
    pub busy: bool,
    /// Stopped for want of disk space.
    pub low_space: Option<LowSpace>,
}

/// Free space that's short of what indexing needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct LowSpace {
    pub free: u64,
    pub needed: u64,
}

/// Whether searching inside books is on, and what it takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Info {
    pub enabled: bool,
    /// Books it would cover.
    pub books: usize,
    /// Roughly the room their index needs.
    pub estimate_bytes: u64,
    /// The room the index takes now.
    pub index_bytes: u64,
}

/// Stops a search that's no longer wanted, from another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(default)]
pub struct Options {
    /// Only this book, paging through its passages rather than through books.
    pub book: Option<BookId>,
    pub offset: usize,
    /// Books on a page.
    pub limit: usize,
    /// Passages shown for each book.
    pub passages: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            book: None,
            offset: 0,
            limit: 20,
            passages: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Passage {
    /// The document it's in, as a reader addresses it.
    pub href: String,
    pub chapter: Option<String>,
    pub snippet: Vec<Part>,
    /// The snippet's text exactly as the book has it, to find it on the page.
    pub quote: String,
    /// How far through the book, about.
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct BookHit {
    pub book_id: BookId,
    pub title: String,
    pub authors: Vec<String>,
    /// Passages that match, of which `passages` shows some.
    pub matches: usize,
    pub passages: Vec<Passage>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Results {
    /// A page of books, best first.
    pub books: Vec<BookHit>,
    pub total_books: usize,
    pub total_matches: usize,
    /// Nothing had every word, so these have some of them.
    pub relaxed: bool,
    pub status: Status,
}

type FreeSpace = dyn Fn(&Path) -> io::Result<u64> + Send + Sync;

/// A library's search index.
pub struct Search {
    store: Store,
    free_space: Box<FreeSpace>,
    retry_after: Duration,
    relist_after: Duration,
    rank_limit: usize,
}

struct Stored {
    hash: FileHash,
    state: i64,
    tries: i64,
    tried: i64,
    first: Option<i64>,
    last: Option<i64>,
}

impl Stored {
    fn rows(&self) -> Option<(i64, i64)> {
        Some((self.first?, self.last?))
    }
}

fn stored(conn: &Connection) -> Result<HashMap<BookId, Stored>> {
    let mut stmt =
        conn.prepare("SELECT book_id, hash, state, tries, tried, first_row, last_row FROM books")?;
    let books = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Stored {
                    hash: r.get(1)?,
                    state: r.get(2)?,
                    tries: r.get(3)?,
                    tried: r.get(4)?,
                    first: r.get(5)?,
                    last: r.get(6)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(books)
}

fn status(books: &[CatalogueEntry], stored: &HashMap<BookId, Stored>) -> Status {
    let mut status = Status::default();
    for book in books.iter().filter(|b| b.is_epub) {
        status.books += 1;
        match stored.get(&book.id).filter(|s| s.hash == book.hash) {
            Some(s) if s.state == OK => status.indexed += 1,
            Some(s) if s.state == FAILED => status.failed += 1,
            Some(s) if s.state == UNAVAILABLE => status.unavailable += 1,
            _ if !book.file.is_file() => status.unavailable += 1,
            _ => {}
        }
    }
    status
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// When the library's database last changed, as far as its files show.
pub type Stamp = [Option<(SystemTime, u64)>; 2];

pub fn library_stamp(root: &Path) -> Stamp {
    ["library.sqlite", "library.sqlite-wal"].map(|name| {
        let meta = std::fs::metadata(root.join(name)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

enum Read {
    Text(Vec<index::Prepared>),
    Unreadable,
    /// Not there just now, or not the file the library describes, such as
    /// part way through a restore.
    Unavailable,
}

fn read(book: &CatalogueEntry) -> Read {
    let same = || file_hash(&book.file).is_ok_and(|hash| hash == book.hash);
    if !same() {
        return Read::Unavailable;
    }
    let mut sections = Vec::new();
    let parsed = match parallax_epub::has_drm(&book.file) {
        Ok(true) => Ok(()),
        _ => parallax_epub::each_section(&book.file, |s| sections.push(index::prepare(s))),
    };
    // Still the same file, so what was read is what the row describes.
    if !same() {
        return Read::Unavailable;
    }
    match parsed {
        Ok(()) => Read::Text(sections),
        Err(parallax_epub::Error::Io { .. }) => Read::Unavailable,
        Err(_) => Read::Unreadable,
    }
}

struct Listing {
    books: Vec<CatalogueEntry>,
    held: HashMap<BookId, Stored>,
    /// Places in `books` still to read, the newest last.
    queue: Vec<usize>,
}

impl Search {
    /// The index of the library at `root`. Nothing is read or made until used.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_store(Store::new(root.into()))
    }

    /// An index made in `dir` for one run, whether or not searching inside
    /// books is on. The caller removes `dir`.
    pub fn temporary(root: impl Into<PathBuf>, dir: impl Into<PathBuf>) -> Self {
        Self::with_store(Store::temporary(root.into(), dir.into()))
    }

    fn with_store(store: Store) -> Self {
        Self {
            store,
            free_space: Box::new(|path: &Path| fs4::available_space(path)),
            retry_after: Duration::from_mins(10),
            relist_after: Duration::from_secs(5),
            rank_limit: MAX_RANKED,
        }
    }

    /// How free disk space is found, for tests.
    #[must_use]
    pub fn with_free_space(
        mut self,
        free: impl Fn(&Path) -> io::Result<u64> + Send + Sync + 'static,
    ) -> Self {
        self.free_space = Box::new(free);
        self
    }

    /// How long a book whose file couldn't be had is left before another try.
    #[must_use]
    pub fn with_retry_after(mut self, after: Duration) -> Self {
        self.retry_after = after;
        self
    }

    /// How often a long pass looks for books added meanwhile.
    #[must_use]
    pub fn with_relist_after(mut self, after: Duration) -> Self {
        self.relist_after = after;
        self
    }

    /// The most matches that are ranked.
    #[must_use]
    pub fn with_rank_limit(mut self, limit: usize) -> Self {
        self.rank_limit = limit;
        self
    }

    pub fn enabled(&self) -> Result<bool> {
        self.store.allowed()
    }

    fn require_enabled(&self) -> Result<()> {
        if self.enabled()? {
            Ok(())
        } else {
            Err(Error::Off)
        }
    }

    pub fn info(&self) -> Result<Info> {
        let books = catalogue(self.store.root())?
            .iter()
            .filter(|b| b.is_epub)
            .count();
        Ok(Info {
            enabled: self.enabled()?,
            books,
            estimate_bytes: books as u64 * BYTES_PER_BOOK,
            index_bytes: self.store.size(),
        })
    }

    /// Removes the index from disk, once nothing is using it.
    pub fn delete(&self) -> Result<()> {
        self.store.delete()
    }

    pub fn status(&self) -> Result<Status> {
        self.require_enabled()?;
        let books = catalogue(self.store.root())?;
        self.store.with(|conn| Ok(status(&books, &stored(conn)?)))
    }

    /// Brings the index up to date: drops books that have gone and reads new
    /// ones, newest first. `progress` is called before each book with how many
    /// are done and how many there are to do, and stops the work by returning
    /// `false`.
    pub fn sync(&self, progress: impl FnMut(usize, usize) -> bool) -> Result<Synced> {
        self.sync_guarded(|| (), progress)
    }

    /// [`Search::sync`], holding what `guard` returns while each book's file is
    /// read, for a caller that must keep files still while others move them.
    pub fn sync_guarded<G>(
        &self,
        guard: impl Fn() -> G,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<Synced> {
        self.require_enabled()?;
        let mut done = Synced::default();
        let Some(_indexing) = self.store.indexing()? else {
            done.busy = true;
            return Ok(done);
        };
        match self.fill(&guard, &mut progress, &mut done) {
            // Turned off while at work.
            Err(Error::Off) => done.cancelled = true,
            other => other?,
        }
        Ok(done)
    }

    /// The library's books, what's held of them, and the ones to read. Drops
    /// books that have gone.
    fn list(&self, attempted: &HashSet<BookId>, done: &mut Synced) -> Result<Listing> {
        let books = catalogue(self.store.root())?;
        let mut held = self.store.with(|conn| stored(conn))?;
        let stale: Vec<BookId> = {
            let epubs: HashMap<BookId, &FileHash> = books
                .iter()
                .filter(|b| b.is_epub)
                .map(|b| (b.id, &b.hash))
                .collect();
            held.iter()
                .filter(|(id, s)| epubs.get(id).is_none_or(|&hash| *hash != s.hash))
                .map(|(&id, _)| id)
                .collect()
        };
        if !stale.is_empty() {
            self.store.with(|conn| index::remove(conn, &stale))?;
            done.removed += stale.len();
            for id in &stale {
                held.remove(id);
            }
        }
        let retry_before = now().saturating_sub_unsigned(self.retry_after.as_secs());
        let queue = books
            .iter()
            .enumerate()
            .filter(|(_, b)| b.is_epub && !attempted.contains(&b.id))
            .filter(|(_, b)| match held.get(&b.id) {
                None => true,
                Some(s) if s.state == READING => true,
                Some(s) => s.state == UNAVAILABLE && s.tried <= retry_before,
            })
            .map(|(i, _)| i)
            .collect();
        Ok(Listing { books, held, queue })
    }

    fn fill<G>(
        &self,
        guard: &impl Fn() -> G,
        progress: &mut impl FnMut(usize, usize) -> bool,
        done: &mut Synced,
    ) -> Result<()> {
        let root = self.store.root();
        let mut attempted = HashSet::new();
        let mut stamp = library_stamp(root);
        let mut listed = Instant::now();
        let mut list = self.list(&attempted, done)?;
        loop {
            // Books added during a long pass shouldn't wait for it to end.
            if listed.elapsed() >= self.relist_after && library_stamp(root) != stamp {
                stamp = library_stamp(root);
                listed = Instant::now();
                list = self.list(&attempted, done)?;
            }
            let Some(at) = list.queue.pop() else {
                return Ok(());
            };
            let book = &list.books[at];
            // Nothing to read, and nothing worth recording.
            if !book.file.is_file() {
                done.unavailable += 1;
                attempted.insert(book.id);
                continue;
            }
            let left = list.queue.len() + 1;
            let needed = SPACE_FLOOR + left as u64 * BYTES_PER_BOOK;
            // An unknown amount of free space doesn't stop the work.
            let free = (self.free_space)(self.store.dir()).unwrap_or(u64::MAX);
            if free < needed {
                done.low_space = Some(LowSpace { free, needed });
                return Ok(());
            }
            if !progress(attempted.len(), attempted.len() + left) {
                done.cancelled = true;
                return Ok(());
            }
            attempted.insert(book.id);
            let tries = list
                .held
                .get(&book.id)
                .filter(|s| s.state == READING)
                .map_or(0, |s| s.tries);
            if tries >= MAX_TRIES {
                self.put(book, FAILED, tries, &[])?;
                done.failed += 1;
                continue;
            }
            // Recorded first: if reading it stops the program, that's known.
            self.put(book, READING, tries + 1, &[])?;
            let read = {
                let _guard = guard();
                read(book)
            };
            match read {
                Read::Text(sections) => {
                    self.put(book, OK, 0, &sections)?;
                    done.added += 1;
                }
                Read::Unreadable => {
                    self.put(book, FAILED, 0, &[])?;
                    done.failed += 1;
                }
                Read::Unavailable => {
                    self.put(book, UNAVAILABLE, 0, &[])?;
                    done.unavailable += 1;
                }
            }
        }
    }

    fn put(
        &self,
        book: &CatalogueEntry,
        state: i64,
        tries: i64,
        sections: &[index::Prepared],
    ) -> Result<()> {
        self.store
            .with(|conn| index::add(conn, book.id, &book.hash, state, tries, sections))
    }

    /// Passages matching `input`, which is taken as plain text: quotes make
    /// exact phrases, and the word being typed matches as a prefix.
    pub fn search(&self, input: &str, options: &Options) -> Result<Results> {
        self.search_with(input, options, &Cancel::default(), || ())
    }

    /// [`Search::search`], stopped by `cancel`, and holding what `guard`
    /// returns while a book's file is read for its snippets.
    pub fn search_with<G>(
        &self,
        input: &str,
        options: &Options,
        cancel: &Cancel,
        guard: impl Fn() -> G,
    ) -> Result<Results> {
        self.require_enabled()?;
        let books = catalogue(self.store.root())?;
        let query = Query::parse(input);
        let found = self.store.with(|conn| {
            let flag = cancel.clone();
            conn.progress_handler(1_000, Some(move || flag.check().is_err()))?;
            let finding = Finding {
                books: &books,
                query: &query,
                options,
                cancel,
                rank_limit: self.rank_limit,
            };
            finding.run(conn, &guard)
        });
        match found {
            Err(Error::Sqlite(e))
                if e.sqlite_error_code() == Some(ErrorCode::OperationInterrupted) =>
            {
                Err(Error::Cancelled)
            }
            other => other,
        }
    }
}

/// What one book has of a match.
struct Matched {
    /// Its best passage's rank; zero when there were too many to rank.
    rank: f64,
    count: usize,
    /// The best passages' ranks and row ids, best first.
    top: Vec<(f64, i64)>,
}

/// Matching books, each with its `keep` best passages: by rank if `by_rank`,
/// else the first ones. One pass over the matches, as ranking a book at a time
/// would repeat FTS5's counting of every word for each of them.
fn matched(
    conn: &Connection,
    matching: &str,
    rows: (i64, i64),
    owners: &[(i64, i64, BookId)],
    keep: usize,
    by_rank: bool,
) -> Result<HashMap<BookId, Matched>> {
    let mut stmt = conn.prepare_cached(if by_rank {
        "SELECT rowid, rank FROM passages
         WHERE passages MATCH ?1 AND rowid BETWEEN ?2 AND ?3"
    } else {
        "SELECT rowid, 0.0 FROM passages
         WHERE passages MATCH ?1 AND rowid BETWEEN ?2 AND ?3"
    })?;
    let mut out: HashMap<BookId, Matched> = HashMap::new();
    let mut found = stmt.query(params![matching, rows.0, rows.1])?;
    while let Some(row) = found.next()? {
        let id: i64 = row.get(0)?;
        let rank: f64 = row.get(1)?;
        // `owners` holds each book's rows, in order.
        let at = owners.partition_point(|&(_, last, _)| last < id);
        if let Some(&(first, _, book)) = owners.get(at)
            && first <= id
        {
            let entry = out.entry(book).or_insert_with(|| Matched {
                rank,
                count: 0,
                top: Vec::new(),
            });
            entry.rank = entry.rank.min(rank);
            entry.count += 1;
            // Rows come in order, so equal ranks stay in reading order.
            let place = entry.top.partition_point(|&(other, _)| other <= rank);
            if place < keep {
                entry.top.insert(place, (rank, id));
                entry.top.truncate(keep);
            }
        }
    }
    Ok(out)
}

/// A section of a result, with its text read back from the book.
struct Section {
    href: String,
    title: Option<String>,
    start: f64,
    span: f64,
    /// Empty when the book can't be read just now.
    blocks: Vec<String>,
    characters: usize,
}

fn section(conn: &Connection, file: &Path, id: i64) -> Result<Section> {
    let mut stmt =
        conn.prepare_cached("SELECT href, title, start, span FROM sections WHERE id = ?1")?;
    let (href, title, start, span) = stmt.query_row([id], |r| {
        Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })?;
    let blocks = parallax_epub::section_text(file, &href).unwrap_or_default();
    let characters = blocks.iter().map(|b| b.chars().count()).sum();
    Ok(Section {
        href,
        title,
        start,
        span,
        blocks,
        characters,
    })
}

/// `None` when the passage can't be read back, such as from a book being
/// removed.
fn passage(
    conn: &Connection,
    sections: &mut HashMap<i64, Section>,
    file: &Path,
    row: i64,
    query: &Query,
) -> Result<Option<Passage>> {
    let id: i64 = conn
        .prepare_cached("SELECT id FROM sections WHERE id <= ?1 ORDER BY id DESC LIMIT 1")?
        .query_row([row], |r| r.get(0))
        .optional()?
        .ok_or(Error::Damaged)?;
    let section = match sections.entry(id) {
        Entry::Occupied(found) => found.into_mut(),
        Entry::Vacant(free) => free.insert(section(conn, file, id)?),
    };
    let block = usize::try_from(row - id).map_err(|_| Error::Damaged)?;
    let Some(text) = section.blocks.get(block) else {
        return Ok(None);
    };
    let excerpt = excerpt::excerpt(text, query);
    let before: usize = section.blocks[..block]
        .iter()
        .map(|b| b.chars().count())
        .sum::<usize>()
        + excerpt.before;
    let within = before as f64 / section.characters.max(1) as f64;
    Ok(Some(Passage {
        href: section.href.clone(),
        chapter: section.title.clone(),
        snippet: excerpt.snippet,
        quote: excerpt.quote,
        fraction: (section.start + section.span * within).clamp(0.0, 1.0),
    }))
}

/// One search, as asked.
struct Finding<'a> {
    books: &'a [CatalogueEntry],
    query: &'a Query,
    options: &'a Options,
    cancel: &'a Cancel,
    rank_limit: usize,
}

impl Finding<'_> {
    fn run<G>(&self, conn: &mut Connection, guard: &impl Fn() -> G) -> Result<Results> {
        let Self {
            books,
            query,
            options,
            cancel,
            rank_limit,
        } = *self;
        cancel.check()?;
        // One view of the index, however much another process writes meanwhile.
        let conn = conn.transaction()?;
        let held = stored(&conn)?;
        let mut results = Results {
            status: status(books, &held),
            ..Results::default()
        };
        if query.is_empty() {
            return Ok(results);
        }
        // Only books still in the library, as they are now.
        let visible: HashMap<BookId, (&CatalogueEntry, &Stored)> = books
            .iter()
            .filter(|b| options.book.is_none_or(|id| id == b.id))
            .filter_map(|b| {
                let s = held.get(&b.id).filter(|s| s.hash == b.hash)?;
                Some((b.id, (b, s)))
            })
            .collect();
        let mut owners: Vec<(i64, i64, BookId)> = held
            .iter()
            .filter_map(|(&id, s)| Some((s.first?, s.last?, id)))
            .collect();
        owners.sort_unstable();
        let everywhere = match options.book {
            Some(id) => match visible.get(&id).and_then(|(_, s)| s.rows()) {
                Some(rows) => rows,
                None => return Ok(results),
            },
            None => (0, i64::MAX),
        };

        let per_book = options.passages.clamp(1, MAX_PASSAGES);
        let (skip_books, take_books, skip) = if options.book.is_some() {
            (0, 1, options.offset)
        } else {
            (options.offset, options.limit.clamp(1, MAX_BOOKS), 0)
        };
        let wanted = skip.saturating_add(per_book);
        let listed = |matching: &str, by_rank: bool| -> Result<HashMap<BookId, Matched>> {
            let mut found = matched(&conn, matching, everywhere, &owners, wanted, by_rank)?;
            found.retain(|id, _| visible.contains_key(id));
            cancel.check()?;
            Ok(found)
        };
        // Ranking costs far more than finding, so very common words go without.
        let search = |matching: &str| -> Result<HashMap<BookId, Matched>> {
            let found = listed(matching, false)?;
            if found.values().map(|f| f.count).sum::<usize>() > rank_limit {
                return Ok(found);
            }
            listed(matching, true)
        };

        let mut found = search(&query.all())?;
        if found.is_empty() && query.may_relax() {
            found = search(&query.any())?;
            results.relaxed = !found.is_empty();
        }
        // Which passages have the words together only orders the rest.
        let mut phrased = match query.phrase() {
            Some(phrase) if !found.is_empty() => listed(&phrase, false)?,
            _ => HashMap::new(),
        };

        results.total_books = found.len();
        results.total_matches = found.values().map(|f| f.count).sum();
        let mut order: Vec<(BookId, Matched)> = found.into_iter().collect();
        order.sort_by(|a, b| {
            (!phrased.contains_key(&a.0))
                .cmp(&!phrased.contains_key(&b.0))
                .then_with(|| a.1.rank.total_cmp(&b.1.rank))
                .then_with(|| b.1.count.cmp(&a.1.count))
                .then_with(|| visible[&a.0].0.title.cmp(&visible[&b.0].0.title))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut sections = HashMap::new();
        for (id, matched) in order.into_iter().skip(skip_books).take(take_books) {
            let (book, _) = visible[&id];
            // Passages with the words together come first.
            let together = phrased.remove(&id).map_or_default(|p| p.top);
            let seen: HashSet<i64> = together.iter().map(|&(_, row)| row).collect();
            let ids = together
                .iter()
                .chain(matched.top.iter().filter(|(_, row)| !seen.contains(row)))
                .map(|&(_, row)| row);
            cancel.check()?;
            let mut passages = Vec::new();
            for row in ids.skip(skip).take(per_book) {
                let _guard = guard();
                passages.extend(passage(&conn, &mut sections, &book.file, row, query)?);
            }
            results.books.push(BookHit {
                book_id: id,
                title: book.title.clone(),
                authors: book.authors.clone(),
                matches: matched.count,
                passages,
            });
        }
        Ok(results)
    }
}
