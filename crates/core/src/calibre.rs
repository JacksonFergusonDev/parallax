//! Moving a calibre library into this one.
//!
//! Only reads the calibre library: `metadata.db` is opened immutable and
//! read-only (calibre may be running), and book files are copied, never
//! moved. calibre's database is the source of truth for its metadata (it only
//! writes metadata into the EPUB when exporting), so title, authors, series,
//! tags, identifiers, publisher, description and cover come from there.
//! EPUB is preferred; a KEPUB-only book (calibre's Kobo plugin keeps one) is
//! cleaned of Kobo markup first, and an Amazon-only book is converted; other
//! books are skipped. Importing
//! again matches books already imported (by calibre's book uuid) or already
//! in the library (same file, ISBN, or title and first author), so it never
//! duplicates.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use parallax_convert::Converter;
use parallax_epub::{Epub, Identifier, Metadata, has_drm, strip_kobo_markup};
use parallax_library::{
    CoverImage, ImportOutcome, Library, LibraryHandle, SnapshotOp, file_hash, stage,
    stage_converted,
};
use parallax_types::{BookId, int_id};
use rusqlite::config::DbConfig;
use rusqlite::limits::Limit;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::ingest;

/// Tables Parallax reads from calibre's `metadata.db`. Every one must be a
/// real base table, never a view or virtual table.
const REQUIRED_TABLES: &[&str] = &[
    "books",
    "authors",
    "books_authors_link",
    "tags",
    "books_tags_link",
    "series",
    "books_series_link",
    "publishers",
    "books_publishers_link",
    "languages",
    "books_languages_link",
    "comments",
    "identifiers",
    "data",
];

/// SQLite VM instructions between progress-handler checks while reading an
/// untrusted calibre database.
const PROGRESS_STEP_OPS: i32 = 10_000;
/// Maximum progress ticks (~1B VM ops) allowed across one calibre read,
/// generous enough for 100,000-book libraries while still bounding hostile DBs.
const MAX_PROGRESS_TICKS: u64 = 100_000;
/// Maximum wall-clock duration allowed for reading one calibre database.
const MAX_READ_DURATION: Duration = Duration::from_secs(30);
/// Maximum length (in bytes) of any SQLite string or blob read from calibre.
const MAX_SQLITE_LENGTH: i32 = 32 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} isn't a calibre library (no metadata.db)")]
    NotALibrary(PathBuf),
    #[error("couldn't read calibre's database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("calibre's database uses an unsupported table definition: {0}")]
    UnsafeDatabase(String),
}

int_id! {
    /// A book in calibre's library, which isn't its id in this one.
    CalibreId
}

/// A book as calibre's database describes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CalibreBook {
    pub id: CalibreId,
    pub uuid: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub tags: Vec<String>,
    /// (scheme, value), e.g. ("isbn", "978…"), ("mobi-asin", "B0…").
    pub identifiers: Vec<(String, String)>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub description: Option<String>,
    /// Upper-case format → file, for files that exist.
    pub formats: Vec<(String, PathBuf)>,
    pub cover: Option<PathBuf>,
}

impl CalibreBook {
    fn format(&self, name: &str) -> Option<&Path> {
        self.formats
            .iter()
            .find(|(f, _)| f == name)
            .map(|(_, p)| p.as_path())
    }

    /// The file Parallax can import, if any, best format first.
    fn source(&self) -> Option<(&Path, Source)> {
        [
            ("EPUB", Source::Epub),
            ("KEPUB", Source::Kepub),
            ("AZW3", Source::Amazon),
            ("MOBI", Source::Amazon),
            ("AZW", Source::Amazon),
            ("PRC", Source::Amazon),
            ("KFX", Source::Amazon),
        ]
        .into_iter()
        .find_map(|(name, source)| Some((self.format(name)?, source)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Epub,
    Kepub,
    Amazon,
}

/// Where calibre says its library is, else calibre's default folder, if it
/// exists.
pub fn default_library() -> Option<PathBuf> {
    default_library_with(cfg!(windows), |name| std::env::var_os(name))
}

fn default_library_with(
    is_windows: bool,
    mut env: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let mut non_empty = |name: &str| env(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = non_empty("HOME").or_else(|| {
        if is_windows {
            non_empty("USERPROFILE")
        } else {
            None
        }
    });
    let mut prefs = Vec::new();
    if let Some(config_dir) = non_empty("CALIBRE_CONFIG_DIRECTORY") {
        prefs.push(config_dir.join("global.py.json"));
    }
    if let Some(home) = &home {
        prefs.push(
            home.join("Library")
                .join("Preferences")
                .join("calibre")
                .join("global.py.json"),
        );
    }
    if !is_windows && let Some(xdg) = non_empty("XDG_CONFIG_HOME") {
        prefs.push(xdg.join("calibre").join("global.py.json"));
    }
    if let Some(home) = &home {
        prefs.push(home.join(".config").join("calibre").join("global.py.json"));
    }
    if let Some(appdata) = non_empty("APPDATA") {
        prefs.push(appdata.join("calibre").join("global.py.json"));
    }
    let configured = prefs.iter().find_map(|p| {
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
        Some(PathBuf::from(json.get("library_path")?.as_str()?))
    });
    configured
        .into_iter()
        .chain(home.map(|h| h.join("Calibre Library")))
        .find(|p| p.join("metadata.db").is_file())
}

/// Every book in the calibre library at `root`, by calibre id.
pub fn read_library(root: &Path) -> Result<Vec<CalibreBook>, Error> {
    read_library_with_limits(root, MAX_PROGRESS_TICKS, MAX_READ_DURATION)
}

fn read_library_with_limits(
    root: &Path,
    max_ticks: u64,
    max_duration: Duration,
) -> Result<Vec<CalibreBook>, Error> {
    let db_path = root.join("metadata.db");
    if !db_path.is_file() {
        return Err(Error::NotALibrary(root.to_owned()));
    }
    // Immutable: no locks, no journal files, nothing written next to it.
    let uri = parallax_paths::sqlite_file_uri(&db_path, "mode=ro&immutable=1");
    let mut conn = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    harden_connection(&mut conn, max_ticks, max_duration)?;
    verify_real_tables(&conn)?;

    let mut authors = grouped(
        &conn,
        "SELECT l.book, a.name FROM books_authors_link l JOIN authors a ON a.id = l.author ORDER BY l.id",
    )?;
    let mut tags = grouped(
        &conn,
        "SELECT l.book, t.name FROM books_tags_link l JOIN tags t ON t.id = l.tag ORDER BY t.name COLLATE NOCASE",
    )?;
    let mut series = grouped(
        &conn,
        "SELECT l.book, s.name FROM books_series_link l JOIN series s ON s.id = l.series",
    )?;
    let mut publishers = grouped(
        &conn,
        "SELECT l.book, p.name FROM books_publishers_link l JOIN publishers p ON p.id = l.publisher",
    )?;
    let mut languages = grouped(
        &conn,
        "SELECT l.book, g.lang_code FROM books_languages_link l JOIN languages g ON g.id = l.lang_code ORDER BY l.item_order",
    )?;
    let mut comments = grouped(&conn, "SELECT book, text FROM comments")?;
    let mut identifiers: HashMap<CalibreId, Vec<(String, String)>> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT book, type, val FROM identifiers ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, CalibreId>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (book, scheme, value) = row?;
            identifiers
                .entry(book)
                .or_default()
                .push((scheme.to_lowercase(), value));
        }
    }
    let mut formats: HashMap<CalibreId, Vec<(String, String)>> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT book, format, name FROM data")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, CalibreId>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (book, format, name) = row?;
            formats.entry(book).or_default().push((format, name));
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, uuid, title, series_index, path, has_cover FROM books ORDER BY sort COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, CalibreId>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<f64>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<bool>>(5)?,
        ))
    })?;
    let mut books = Vec::new();
    for row in rows {
        let (id, uuid, title, index, path, has_cover) = row?;
        // The database may be someone else's: its paths mustn't lead out of
        // the library and pull in other files from this computer.
        let dir = inside(&path).then(|| root.join(&path));
        let series = series.remove(&id).and_then(|s| s.into_iter().next());
        let book_formats = formats
            .remove(&id)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(format, name)| {
                let file = format!("{name}.{}", format.to_lowercase());
                let file = dir.as_ref().filter(|_| inside(&file))?.join(file);
                Some((format.to_uppercase(), file))
            })
            .filter(|(_, file)| file.is_file())
            .collect();
        let cover = dir.map(|dir| dir.join("cover.jpg"));
        books.push(CalibreBook {
            id,
            uuid,
            title,
            authors: authors.remove(&id).unwrap_or_default(),
            series_index: series.as_ref().and(index).map(format_index),
            series,
            tags: tags.remove(&id).unwrap_or_default(),
            identifiers: identifiers.remove(&id).unwrap_or_default(),
            publisher: publishers.remove(&id).and_then(|p| p.into_iter().next()),
            language: languages.remove(&id).and_then(|l| l.into_iter().next()),
            description: comments.remove(&id).and_then(|c| c.into_iter().next()),
            formats: book_formats,
            cover: cover.filter(|cover| has_cover.unwrap_or(false) && cover.is_file()),
        });
    }
    Ok(books)
}

/// Whether a relative path stays under the folder it is joined to.
fn inside(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

/// Hardens an untrusted SQLite connection before any query runs: disables
/// trusted schema, enables defensive mode, turns off triggers and views, and
/// installs a bounded progress handler so hostile queries cannot hang.
fn harden_connection(
    conn: &mut Connection,
    max_ticks: u64,
    max_duration: Duration,
) -> rusqlite::Result<()> {
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
    conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_SQLITE_LENGTH)?;
    let started = Instant::now();
    let mut ticks = 0u64;
    conn.progress_handler(
        PROGRESS_STEP_OPS,
        Some(move || {
            ticks = ticks.saturating_add(1);
            ticks > max_ticks || started.elapsed() > max_duration
        }),
    )?;
    Ok(())
}

/// Verifies every table Parallax queries is a real base table (not a view,
/// virtual table or shadow table) before reading from it.
fn verify_real_tables(conn: &Connection) -> Result<(), Error> {
    let mut master_types: HashMap<String, (String, Option<String>)> = HashMap::new();
    {
        // Filter to tables and views so an index or trigger sharing a table's
        // name cannot overwrite the table entry.
        let mut stmt = conn.prepare(
            "SELECT lower(name), type, sql FROM sqlite_master
             WHERE name IS NOT NULL AND type IN ('table', 'view')",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (name, kind, sql) = row?;
            master_types.insert(name, (kind, sql));
        }
    }

    let mut pragma_types: HashMap<String, String> = HashMap::new();
    {
        let mut stmt =
            conn.prepare("SELECT lower(name), type FROM pragma_table_list WHERE schema = 'main'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (name, kind) = row?;
            pragma_types.insert(name, kind);
        }
    }

    for &table in REQUIRED_TABLES {
        let Some((master_kind, sql)) = master_types.get(table) else {
            return Err(Error::UnsafeDatabase(format!("missing table `{table}`")));
        };
        if master_kind != "table" {
            return Err(Error::UnsafeDatabase(format!(
                "`{table}` is a {master_kind}, not a table"
            )));
        }
        if sql.as_deref().is_some_and(is_virtual_table_sql) {
            return Err(Error::UnsafeDatabase(format!(
                "`{table}` is a virtual table"
            )));
        }
        if pragma_types.get(table).map(String::as_str) != Some("table") {
            let actual = pragma_types.get(table).map_or("unknown", String::as_str);
            return Err(Error::UnsafeDatabase(format!(
                "`{table}` has table_list type `{actual}`"
            )));
        }
    }
    Ok(())
}

/// Detects `CREATE VIRTUAL TABLE` declarations even with leading or inline
/// whitespace and SQL comments between tokens.
fn is_virtual_table_sql(sql: &str) -> bool {
    let mut rest = sql;
    let mut tokens = Vec::with_capacity(3);
    while tokens.len() < 3 {
        // Skip whitespace and SQL comments before each token.
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix("--") {
                rest = after.split_once('\n').map_or("", |(_, tail)| tail);
            } else if let Some(after) = rest.strip_prefix("/*") {
                rest = after.split_once("*/").map_or("", |(_, tail)| tail);
            } else {
                break;
            }
        }
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        if end == 0 {
            break;
        }
        tokens.push(&rest[..end]);
        rest = &rest[end..];
    }
    tokens.len() == 3
        && tokens[0].eq_ignore_ascii_case("create")
        && tokens[1].eq_ignore_ascii_case("virtual")
        && tokens[2].eq_ignore_ascii_case("table")
}

/// `book id → values` from a two-column query.
fn grouped(conn: &Connection, sql: &str) -> rusqlite::Result<HashMap<CalibreId, Vec<String>>> {
    let mut map: HashMap<CalibreId, Vec<String>> = HashMap::new();
    let mut stmt = conn.prepare(sql)?;
    for row in stmt.query_map([], |r| {
        Ok((r.get::<_, CalibreId>(0)?, r.get::<_, Option<String>>(1)?))
    })? {
        let (book, value) = row?;
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            map.entry(book).or_default().push(value);
        }
    }
    Ok(map)
}

/// calibre stores series numbers as REAL: 1.0 → "1", 2.5 → "2.5".
fn format_index(index: f64) -> String {
    index.to_string()
}

/// What importing the library would do, without changing anything.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CalibrePreview {
    pub total: usize,
    /// Books with an EPUB (or KEPUB) not yet in this library.
    pub new: usize,
    /// Books already imported or already in this library.
    pub already: usize,
    /// Books without an EPUB or KEPUB, by their formats ("PDF", "AZW3, MOBI").
    pub no_epub: Vec<(String, usize)>,
}

pub fn preview(library: &Library, books: &[CalibreBook]) -> CalibrePreview {
    let mut out = CalibrePreview {
        total: books.len(),
        ..CalibrePreview::default()
    };
    let mut no_epub: HashMap<String, usize> = HashMap::new();
    for book in books {
        if book.source().is_none() {
            let mut formats: Vec<&str> = book.formats.iter().map(|(f, _)| f.as_str()).collect();
            formats.sort_unstable();
            let key = if formats.is_empty() {
                "no files".to_owned()
            } else {
                formats.join(", ")
            };
            *no_epub.entry(key).or_default() += 1;
        } else if existing(library, book).is_some() {
            out.already += 1;
        } else {
            out.new += 1;
        }
    }
    out.no_epub = no_epub.into_iter().collect();
    out.no_epub
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The library book this calibre book already is, if any.
fn existing(library: &Library, book: &CalibreBook) -> Option<BookId> {
    if let Some(id) = book
        .uuid
        .as_deref()
        .and_then(|u| library.calibre_link(u).ok().flatten())
        .filter(|&id| library.book(id).is_ok())
    {
        return Some(id);
    }
    let meta = Metadata {
        title: Some(book.title.clone()),
        authors: book.authors.clone(),
        identifiers: identifiers(book),
        ..Metadata::default()
    };
    library.find_similar_to(&meta).ok().flatten()
}

fn identifiers(book: &CalibreBook) -> Vec<Identifier> {
    book.identifiers
        .iter()
        .map(|(scheme, value)| Identifier {
            scheme: Some(scheme.clone()),
            value: value.clone(),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CalibreImport {
    Added {
        book_id: BookId,
    },
    /// Already in this library; left as it is.
    Matched {
        book_id: BookId,
    },
    Skipped {
        reason: String,
    },
}

type CalibreImportResult<E> = Result<CalibreImport, E>;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CalibreImportOutcome {
    pub calibre_id: CalibreId,
    pub title: String,
    #[serde(serialize_with = "crate::wire::result")]
    #[cfg_attr(feature = "bindings", specta(type = CalibreImportResult<String>))]
    pub result: CalibreImportResult<ingest::Error>,
}
const _: fn(CalibreImportOutcome) -> CalibreImportResult<ingest::Error> = |outcome| outcome.result;

/// Imports `books` into `library`, using `amazon` to turn books that only have
/// Amazon formats into EPUBs. `on_progress(index, total, title)` is called
/// before each book.
pub fn import(
    library: &mut impl LibraryHandle,
    amazon: &dyn Converter,
    books: &[CalibreBook],
    mut on_progress: impl FnMut(usize, usize, &str),
) -> Vec<CalibreImportOutcome> {
    let total = books.len();
    // Only adds books, so worth doing without a snapshot if one can't be made.
    if total > 0 {
        let _ = library.with(|l| l.snapshot(SnapshotOp::Calibre, Some(&format!("{total} books"))));
    }
    books
        .iter()
        .enumerate()
        .map(|(i, book)| {
            on_progress(i + 1, total, &book.title);
            CalibreImportOutcome {
                calibre_id: book.id,
                title: book.title.clone(),
                result: import_one(library, amazon, book),
            }
        })
        .collect()
}

fn import_one(
    library: &mut impl LibraryHandle,
    amazon: &dyn Converter,
    book: &CalibreBook,
) -> Result<CalibreImport, ingest::Error> {
    let link = |library: &Library, book_id: BookId| match &book.uuid {
        Some(uuid) => library.record_calibre_link(uuid, book_id),
        None => Ok(()),
    };
    let Some((source, kind)) = book.source() else {
        let formats: Vec<&str> = book.formats.iter().map(|(f, _)| f.as_str()).collect();
        return Ok(CalibreImport::Skipped {
            reason: if formats.is_empty() {
                "no book file".to_owned()
            } else {
                format!("no EPUB ({})", formats.join(", "))
            },
        });
    };
    let matched = |library: &Library| -> parallax_library::Result<_> {
        let Some(id) = existing(library, book) else {
            return Ok(None);
        };
        link(library, id)?;
        Ok(Some(CalibreImport::Matched { book_id: id }))
    };
    if let Some(done) = library.with(|library| matched(library))? {
        return Ok(done);
    }
    let drm = || CalibreImport::Skipped {
        reason: "DRM-protected".to_owned(),
    };
    if kind != Source::Amazon && has_drm(source)? {
        return Ok(drm());
    }
    let workdir = tempfile::tempdir()?;
    let stem = source
        .file_stem()
        .map_or_else(|| "book".into(), |s| s.to_string_lossy());
    let clean = workdir.path().join(format!("{stem}.epub"));
    let file = match kind {
        Source::Epub => source,
        Source::Kepub => {
            strip_kobo_markup(source, &clean)?;
            &clean
        }
        Source::Amazon => match amazon.convert(source, &clean) {
            Ok(()) => &clean,
            Err(parallax_convert::Error::DrmProtected(_)) => return Ok(drm()),
            Err(e) => return Err(e.into()),
        },
    };
    // Fail early with a clear message rather than inside the library.
    Epub::open(file)?;
    let staged = if kind == Source::Amazon {
        stage_converted(library, file, source, file_hash(source)?)?
    } else {
        stage(library, file)?
    };
    // calibre's cover is the one its user chose; a broken one keeps the EPUB's
    // own.
    let cover = book
        .cover
        .as_ref()
        .and_then(|cover| CoverImage::read(&std::fs::read(cover).ok()?).ok());
    library.with(|library| {
        // Added another way since it was looked for.
        if let Some(done) = matched(library)? {
            return Ok(done);
        }
        let added = match staged.add_to(library)? {
            ImportOutcome::Added { book: added, .. } => added,
            ImportOutcome::AlreadyInLibrary { book: same } => {
                link(library, same.id)?;
                return Ok(CalibreImport::Matched { book_id: same.id });
            }
        };
        let mut edit = added.edit();
        edit.title.clone_from(&book.title);
        if !book.authors.is_empty() {
            edit.authors.clone_from(&book.authors);
        }
        edit.series.clone_from(&book.series);
        edit.series_index.clone_from(&book.series_index);
        edit.tags.clone_from(&book.tags);
        library.update_from_import(added.id, &edit)?;
        library.fill_details(
            added.id,
            &identifiers(book),
            book.publisher.as_deref(),
            book.description.as_deref(),
            book.language.as_deref(),
        )?;
        if let Some(cover) = &cover {
            let _ = library.store_cover(added.id, cover, false);
        }
        link(library, added.id)?;
        Ok(CalibreImport::Added { book_id: added.id })
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn outcomes_serialize_failures_as_their_message() {
        let outcome = |result| CalibreImportOutcome {
            calibre_id: CalibreId::new(3),
            title: "Dune".into(),
            result,
        };
        assert_eq!(
            serde_json::to_string(&outcome(Err(parallax_epub::Error::Invalid(
                "no spine".into()
            )
            .into())))
            .unwrap(),
            r#"{"calibre_id":3,"title":"Dune","result":{"Err":"not a valid EPUB: no spine"}}"#
        );
        assert_eq!(
            serde_json::to_string(&outcome(Ok(CalibreImport::Matched {
                book_id: BookId::new(1)
            })))
            .unwrap(),
            r#"{"calibre_id":3,"title":"Dune","result":{"Ok":{"kind":"matched","book_id":1}}}"#
        );
    }

    fn touch_library(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("metadata.db"), b"").unwrap();
    }

    fn write_prefs(file: &Path, library: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let json = serde_json::json!({ "library_path": library });
        std::fs::write(file, json.to_string()).unwrap();
    }

    fn env_from<'a>(vars: &'a [(&'a str, PathBuf)]) -> impl FnMut(&str) -> Option<OsString> + 'a {
        move |key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.as_os_str().to_os_string())
        }
    }

    #[test]
    fn default_library_honors_calibre_config_and_xdg_on_unix() {
        let root = tempfile::tempdir().unwrap();
        let xdg = root.path().join("xdg");
        let xdg_lib = root.path().join("from-xdg");
        touch_library(&xdg_lib);
        write_prefs(&xdg.join("calibre/global.py.json"), &xdg_lib);

        let home = root.path().join("home");
        let vars = [("HOME", home.clone()), ("XDG_CONFIG_HOME", xdg.clone())];
        assert_eq!(
            default_library_with(false, env_from(&vars)),
            Some(xdg_lib.clone())
        );

        let override_cfg = root.path().join("calibre-cfg");
        let override_lib = root.path().join("from-override");
        touch_library(&override_lib);
        write_prefs(&override_cfg.join("global.py.json"), &override_lib);

        let vars = [
            ("HOME", home),
            ("XDG_CONFIG_HOME", xdg),
            ("CALIBRE_CONFIG_DIRECTORY", override_cfg),
        ];
        assert_eq!(
            default_library_with(false, env_from(&vars)),
            Some(override_lib)
        );
    }

    #[test]
    fn default_library_falls_back_to_userprofile_on_windows() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile");
        let default_lib = profile.join("Calibre Library");
        touch_library(&default_lib);

        let vars = [("USERPROFILE", profile)];
        assert_eq!(
            default_library_with(true, env_from(&vars)),
            Some(default_lib)
        );
        assert_eq!(default_library_with(false, env_from(&vars)), None);
    }

    #[test]
    fn detects_virtual_table_sql_with_comments_and_whitespace() {
        assert!(is_virtual_table_sql(
            "CREATE VIRTUAL TABLE books USING fts5(x)"
        ));
        assert!(is_virtual_table_sql(
            "/* comment */ -- line\n  create   virtual\ttable t using fts5(a)"
        ));
        assert!(is_virtual_table_sql(
            "CREATE /* inline */ VIRTUAL -- line\n TABLE books USING fts5(x)"
        ));
        assert!(!is_virtual_table_sql("CREATE TABLE books (id INT)"));
    }

    #[test]
    fn harden_connection_caps_sqlite_length_limit() {
        let mut conn = Connection::open_in_memory().unwrap();
        harden_connection(&mut conn, MAX_PROGRESS_TICKS, MAX_READ_DURATION).unwrap();
        assert_eq!(
            conn.limit(Limit::SQLITE_LIMIT_LENGTH).unwrap(),
            MAX_SQLITE_LENGTH
        );
    }

    #[test]
    fn progress_handler_interrupts_expensive_queries() {
        let mut conn = Connection::open_in_memory().unwrap();
        harden_connection(&mut conn, 1, Duration::from_secs(30)).unwrap();
        let err = conn
            .query_row(
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c) SELECT count(*) FROM c",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_err();
        assert_eq!(
            err.sqlite_error_code(),
            Some(rusqlite::ErrorCode::OperationInterrupted),
            "expected SQLITE_INTERRUPT, got: {err}"
        );
    }
}
