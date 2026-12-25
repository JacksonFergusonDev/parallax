//! Searching inside every book in the library.
//!
//! [`Search::sync`] brings the index up to date with the library, one book at
//! a time, and [`Search::search`] answers from it. Only EPUBs have text: comics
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

use parallax_library::{CatalogueEntry, catalogue};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub use excerpt::Part;
use index::{FAILED, OK, SPAN, Store};
use query::Query;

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
}

pub type Result<T> = std::result::Result<T, Error>;

/// How much of the library the index covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Books with text to index, comics aside.
    pub books: usize,
    pub indexed: usize,
    /// Books that couldn't be read.
    pub failed: usize,
}

impl Status {
    /// Books still to be read into the index.
    pub fn pending(&self) -> usize {
        self.books.saturating_sub(self.indexed + self.failed)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Synced {
    pub added: usize,
    pub removed: usize,
    pub failed: usize,
    /// Stopped early; the rest is done next time.
    pub cancelled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Only this book, paging through its passages rather than through books.
    pub book: Option<i64>,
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
pub struct BookHit {
    pub book_id: i64,
    pub title: String,
    pub authors: Vec<String>,
    /// Passages that match, of which `passages` shows some.
    pub matches: usize,
    pub passages: Vec<Passage>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Results {
    /// A page of books, best first.
    pub books: Vec<BookHit>,
    pub total_books: usize,
    pub total_matches: usize,
    /// Nothing had every word, so these have some of them.
    pub relaxed: bool,
    pub status: Status,
}

/// A library's search index.
pub struct Search {
    store: Store,
}

struct Stored {
    hash: String,
    state: i64,
    first: Option<i64>,
    last: Option<i64>,
}

impl Stored {
    fn rows(&self) -> Option<(i64, i64)> {
        Some((self.first? * SPAN, self.last? * SPAN + SPAN - 1))
    }
}

fn stored(conn: &Connection) -> Result<HashMap<i64, Stored>> {
    let mut stmt =
        conn.prepare("SELECT book_id, hash, state, first_section, last_section FROM books")?;
    let books = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Stored {
                    hash: r.get(1)?,
                    state: r.get(2)?,
                    first: r.get(3)?,
                    last: r.get(4)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(books)
}

fn status(books: &[CatalogueEntry], stored: &HashMap<i64, Stored>) -> Status {
    let mut status = Status::default();
    for book in books.iter().filter(|b| b.is_epub) {
        status.books += 1;
        match stored.get(&book.id) {
            Some(s) if s.hash == book.hash && s.state == OK => status.indexed += 1,
            Some(s) if s.hash == book.hash => status.failed += 1,
            _ => {}
        }
    }
    status
}

enum Read {
    Text(Vec<index::Prepared>),
    Unreadable,
    /// Not there just now, such as a book being removed; try again later.
    Gone,
}

fn read(book: &CatalogueEntry) -> Read {
    if parallax_epub::has_drm(&book.file).unwrap_or(false) {
        return Read::Text(Vec::new());
    }
    match parallax_epub::text(&book.file) {
        Ok(sections) => Read::Text(index::prepare(sections)),
        Err(parallax_epub::Error::Io { .. }) => Read::Gone,
        Err(_) if !book.file.is_file() => Read::Gone,
        Err(_) => Read::Unreadable,
    }
}

impl Search {
    /// The index of the library at `root`. Nothing is read or made until used.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            store: Store::new(root.into()),
        }
    }

    pub fn status(&self) -> Result<Status> {
        let books = catalogue(self.store.root())?;
        self.store.with(|conn| Ok(status(&books, &stored(conn)?)))
    }

    /// Brings the index up to date: drops books that have gone and reads new
    /// ones. `progress` is called before each book with how many are done and
    /// how many there are to do, and stops the work by returning `false`.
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
        let books = catalogue(self.store.root())?;
        let epubs: HashMap<i64, &CatalogueEntry> = books
            .iter()
            .filter(|b| b.is_epub)
            .map(|b| (b.id, b))
            .collect();
        let held = self.store.with(|conn| stored(conn))?;
        let stale: Vec<i64> = held
            .iter()
            .filter(|(id, s)| epubs.get(id).is_none_or(|b| b.hash != s.hash))
            .map(|(&id, _)| id)
            .collect();
        let mut done = Synced::default();
        if !stale.is_empty() {
            self.store.with(|conn| index::remove(conn, &stale))?;
            done.removed = stale.len();
        }
        let todo: Vec<&CatalogueEntry> = books
            .iter()
            .filter(|b| b.is_epub && held.get(&b.id).is_none_or(|s| s.hash != b.hash))
            .collect();
        for (i, book) in todo.iter().enumerate() {
            if !progress(i, todo.len()) {
                done.cancelled = true;
                break;
            }
            let text = {
                let _guard = guard();
                read(book)
            };
            let (state, sections) = match text {
                Read::Text(sections) => (OK, sections),
                Read::Unreadable => (FAILED, Vec::new()),
                Read::Gone => continue,
            };
            self.store
                .with(|conn| index::add(conn, book.id, &book.hash, state, &sections))?;
            if state == OK {
                done.added += 1;
            } else {
                done.failed += 1;
            }
        }
        Ok(done)
    }

    /// Passages matching `input`, which is taken as plain text: quotes make
    /// exact phrases, and the word being typed matches as a prefix.
    pub fn search(&self, input: &str, options: &Options) -> Result<Results> {
        let books = catalogue(self.store.root())?;
        let query = Query::parse(input);
        self.store.with(|conn| find(conn, &books, &query, options))
    }
}

/// What one book has of a match.
struct Matched {
    rank: f64,
    count: usize,
    /// The best passages' ranks and row ids, best first.
    top: Vec<(f64, i64)>,
}

/// Matching books, each with its `keep` best passages. One pass over the
/// matches: ranking a book at a time would repeat FTS5's counting of every
/// word for each of them.
fn ranked(
    conn: &Connection,
    matching: &str,
    rows: (i64, i64),
    owners: &[(i64, i64, i64)],
    keep: usize,
) -> Result<HashMap<i64, Matched>> {
    let mut stmt = conn.prepare_cached(
        "SELECT rowid, rank FROM passages
         WHERE passages MATCH ?1 AND rowid BETWEEN ?2 AND ?3",
    )?;
    let mut out: HashMap<i64, Matched> = HashMap::new();
    let mut found = stmt.query(params![matching, rows.0, rows.1])?;
    while let Some(row) = found.next()? {
        let id: i64 = row.get(0)?;
        let section = id / SPAN;
        let rank: f64 = row.get(1)?;
        // `owners` holds each book's sections, in order.
        let at = owners.partition_point(|&(_, last, _)| last < section);
        if let Some(&(first, _, book)) = owners.get(at)
            && first <= section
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
        conn.prepare_cached("SELECT href, title, start, span, first FROM sections WHERE id = ?1")?;
    let (href, title, start, span, first) = stmt.query_row([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let first = usize::try_from(first).map_err(|_| Error::Damaged)?;
    let mut blocks = parallax_epub::section_text(file, &href).unwrap_or_default();
    blocks.drain(..first.min(blocks.len()));
    blocks.truncate(usize::try_from(SPAN).unwrap_or(usize::MAX));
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
    let id = row / SPAN;
    let section = match sections.entry(id) {
        Entry::Occupied(found) => found.into_mut(),
        Entry::Vacant(free) => free.insert(section(conn, file, id)?),
    };
    let block = usize::try_from(row % SPAN).map_err(|_| Error::Damaged)?;
    let Some(text) = section.blocks.get(block) else {
        return Ok(None);
    };
    let before: usize = section.blocks[..block]
        .iter()
        .map(|b| b.chars().count())
        .sum();
    let within = before as f64 / section.characters.max(1) as f64;
    let excerpt = excerpt::excerpt(text, query);
    Ok(Some(Passage {
        href: section.href.clone(),
        chapter: section.title.clone(),
        snippet: excerpt.snippet,
        quote: excerpt.quote,
        fraction: (section.start + section.span * within).clamp(0.0, 1.0),
    }))
}

fn find(
    conn: &mut Connection,
    books: &[CatalogueEntry],
    query: &Query,
    options: &Options,
) -> Result<Results> {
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
    let visible: HashMap<i64, (&CatalogueEntry, &Stored)> = books
        .iter()
        .filter(|b| options.book.is_none_or(|id| id == b.id))
        .filter_map(|b| {
            let s = held.get(&b.id).filter(|s| s.hash == b.hash)?;
            Some((b.id, (b, s)))
        })
        .collect();
    let mut owners: Vec<(i64, i64, i64)> = held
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
    let search = |matching: &str| -> Result<HashMap<i64, Matched>> {
        let mut found = ranked(&conn, matching, everywhere, &owners, wanted)?;
        found.retain(|id, _| visible.contains_key(id));
        Ok(found)
    };

    let mut found = search(&query.all())?;
    if found.is_empty() && query.may_relax() {
        found = search(&query.any())?;
        results.relaxed = !found.is_empty();
    }
    let mut phrased = match query.phrase() {
        Some(phrase) if !found.is_empty() => search(&phrase)?,
        _ => HashMap::new(),
    };

    results.total_books = found.len();
    results.total_matches = found.values().map(|f| f.count).sum();
    let mut order: Vec<(i64, Matched)> = found.into_iter().collect();
    order.sort_by(|a, b| {
        (!phrased.contains_key(&a.0))
            .cmp(&!phrased.contains_key(&b.0))
            .then_with(|| a.1.rank.total_cmp(&b.1.rank))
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
        let mut passages = Vec::new();
        for row in ids.skip(skip).take(per_book) {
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
