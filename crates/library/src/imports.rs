//! Adding books. Reading, converting and copying a file takes seconds, so it
//! happens in `importing/` beside the books and without the library. Adding the
//! result is one short step: a row, and a folder renamed into place.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use parallax_comic::{Cbz, Manga};
use parallax_epub::{Contributor, Epub, Identifier, Metadata};
use rusqlite::params;
use serde::Serialize;
use tempfile::TempDir;

use crate::book::json;
use crate::comics::{self, COMICS_KIND};
use crate::covers::thumbnail;
use crate::error::io_err;
use crate::files::book_dir;
use crate::removal::HIGHEST_ID;
use crate::time::{now, now_millis};
use crate::{
    Book, Direction, Error, Format, Kind, Library, LibraryHandle, Result, file_hash,
    normalize_authors,
};

const STAGING_DIR: &str = "importing";
/// A folder this old was left by an import that was cut off.
const ABANDONED: Duration = Duration::from_hours(24);

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportOutcome {
    Added {
        book: Book,
        /// Another book with the same ISBN or title and first author.
        possible_duplicate_of: Option<i64>,
    },
    /// The exact same file is already in the library.
    AlreadyInLibrary { book: Book },
}

/// A file read for the library, to be added in one step.
pub struct StagedBook(Staged);

enum Staged {
    /// The exact same file was already there, as this book.
    InLibrary {
        hash: String,
        id: i64,
    },
    New(Box<NewBook>),
}

/// A copy of a new book and what its file says about it.
struct NewBook {
    /// Holds `folder` until it's in place, and is deleted if it never is.
    _work: TempDir,
    folder: PathBuf,
    hash: String,
    file_size: u64,
    original_name: String,
    has_cover: bool,
    details: Details,
}

struct Details {
    title: String,
    authors: Vec<String>,
    contributors: Vec<Contributor>,
    series: Option<String>,
    series_index: Option<String>,
    tags: Vec<String>,
    language: Option<String>,
    publisher: Option<String>,
    published: Option<String>,
    description: Option<String>,
    identifiers: Vec<Identifier>,
    words: Option<u64>,
    pages: Option<u64>,
    pages_estimated: bool,
    format: Format,
    manga: Option<Manga>,
}

/// Reads an EPUB, or a comic (CBZ, or CB7 or PDF, which are kept as CBZ),
/// unless it's in the library.
pub fn stage(library: &mut impl LibraryHandle, path: &Path) -> Result<StagedBook> {
    let hash = file_hash(path)?;
    stage_new(library, hash, |staging, hash| {
        let work = Work::new(staging)?;
        if parallax_comic::is_pdf(path) {
            let cbz = work.file(Format::Cbz);
            parallax_comic::pdf_to_cbz(path, &cbz)?;
            return work.comic(path, hash);
        }
        match comics::comic_format(path) {
            Some(parallax_comic::Format::Zip) => {
                work.copy(path, Format::Cbz)?;
                work.comic(path, hash)
            }
            // RAR returns a clear unsupported-format error.
            Some(_) => {
                parallax_comic::convert_to_cbz(path, &work.file(Format::Cbz))?;
                work.comic(path, hash)
            }
            None => work.epub(path, path, hash),
        }
    })
}

/// Reads `epub`, a conversion of `original`. The book is identified by
/// `original`, whose hash is `hash`, so adding that file again finds it even
/// though conversion needn't produce identical bytes.
pub fn stage_converted(
    library: &mut impl LibraryHandle,
    epub: &Path,
    original: &Path,
    hash: String,
) -> Result<StagedBook> {
    stage_new(library, hash, |staging, hash| {
        Work::new(staging)?.epub(epub, original, hash)
    })
}

fn stage_new(
    library: &mut impl LibraryHandle,
    hash: String,
    read: impl FnOnce(&Path, String) -> Result<NewBook>,
) -> Result<StagedBook> {
    if let Some(known) = StagedBook::in_library(library, &hash)? {
        return Ok(known);
    }
    let staging = library.with(|library| library.root().join(STAGING_DIR));
    let new = read(&staging, hash)?;
    Ok(StagedBook(Staged::New(Box::new(new))))
}

impl StagedBook {
    /// The book already made from the file with this hash, if any, for looking
    /// before converting the file.
    pub fn in_library(library: &mut impl LibraryHandle, hash: &str) -> Result<Option<Self>> {
        let known = library.with(|library| library.book_with_hash(hash))?;
        Ok(known.map(|book| {
            Self(Staged::InLibrary {
                hash: hash.to_owned(),
                id: book.id,
            })
        }))
    }

    /// Adds the book, unless the same file got there first.
    pub fn add_to(self, library: &mut Library) -> Result<ImportOutcome> {
        match self.0 {
            Staged::InLibrary { hash, id } => Ok(ImportOutcome::AlreadyInLibrary {
                // Looked up again: it may have been removed since.
                book: library.book_with_hash(&hash)?.ok_or(Error::NotFound(id))?,
            }),
            Staged::New(new) => library.add_new(&new),
        }
    }
}

/// A book's folder while it's being made.
struct Work {
    dir: TempDir,
    folder: PathBuf,
}

impl Work {
    fn new(staging: &Path) -> Result<Self> {
        let make = || {
            fs::create_dir_all(staging)?;
            let dir = tempfile::tempdir_in(staging)?;
            // A folder of its own: the temporary one is private to this user,
            // and books' folders aren't.
            let folder = dir.path().join("book");
            fs::create_dir(&folder)?;
            Ok(Self { dir, folder })
        };
        make().map_err(|e| io_err(staging, e))
    }

    fn file(&self, format: Format) -> PathBuf {
        self.folder.join(format!("book.{}", format.extension()))
    }

    fn copy(&self, from: &Path, format: Format) -> Result<()> {
        let to = self.file(format);
        fs::copy(from, &to).map_err(|e| io_err(&to, e))?;
        Ok(())
    }

    fn epub(self, epub: &Path, original: &Path, hash: String) -> Result<NewBook> {
        self.copy(epub, Format::Epub)?;
        let book = Epub::open(self.file(Format::Epub))?;
        let meta = book.metadata();
        let extent = book.extent().ok();
        let details = Details {
            title: meta.title.unwrap_or_else(|| {
                original
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
            authors: normalize_authors(&meta.authors),
            contributors: meta.contributors,
            series: meta.series,
            series_index: meta.series_index,
            tags: meta.tags,
            language: meta.language,
            publisher: meta.publisher,
            published: meta.published,
            description: meta.description,
            identifiers: meta.identifiers,
            words: extent.map(|e| e.words),
            pages: extent.and_then(|e| e.pages),
            pages_estimated: extent.is_none_or(|e| e.pages_estimated),
            format: Format::Epub,
            manga: None,
        };
        let cover = book.cover().ok().flatten().map(|c| c.data);
        self.finish(original, hash, cover.as_deref(), details)
    }

    /// Finishes a comic whose CBZ is in place, with metadata from its
    /// ComicInfo.xml or the name of `original`, the file it was made from.
    fn comic(self, original: &Path, hash: String) -> Result<NewBook> {
        let mut comic = Cbz::open(&self.file(Format::Cbz))?;
        let meta = comics::comic_meta(comic.comic_info(), &file_name(original));
        let cover = comic.read_page(comic.cover_index()).ok();
        let details = Details {
            title: meta.title,
            authors: meta.authors,
            contributors: meta.contributors,
            series_index: meta.series.as_ref().and(meta.series_index),
            series: meta.series,
            tags: meta.tags,
            language: meta.language,
            publisher: meta.publisher,
            published: meta.published,
            description: meta.description,
            identifiers: meta.identifiers,
            words: None,
            pages: Some(comic.pages().len() as u64),
            pages_estimated: false,
            format: Format::Cbz,
            manga: meta.manga,
        };
        self.finish(original, hash, cover.as_deref(), details)
    }

    fn finish(
        self,
        original: &Path,
        hash: String,
        cover: Option<&[u8]>,
        details: Details,
    ) -> Result<NewBook> {
        let file = self.file(details.format);
        let file_size = fs::metadata(&file).map_err(|e| io_err(&file, e))?.len();
        // A cover that can't be decoded leaves the book without one in the grid.
        let has_cover = cover
            .and_then(thumbnail)
            .is_some_and(|jpeg| fs::write(self.folder.join("cover.jpg"), jpeg).is_ok());
        Ok(NewBook {
            _work: self.dir,
            folder: self.folder,
            hash,
            file_size,
            original_name: file_name(original),
            has_cover,
            details,
        })
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Library {
    /// Imports an EPUB, or a comic (CBZ, or CB7 or PDF, which are kept
    /// as CBZ).
    pub fn import(&mut self, path: &Path) -> Result<ImportOutcome> {
        stage(self, path)?.add_to(self)
    }

    fn add_new(&mut self, new: &NewBook) -> Result<ImportOutcome> {
        if let Some(book) = self.book_with_hash(&new.hash)? {
            return Ok(ImportOutcome::AlreadyInLibrary { book });
        }
        let d = &new.details;
        let (kind, direction) = match d.format {
            Format::Epub => (Kind::Book, Direction::Ltr),
            Format::Cbz => {
                let default_is_manga = self.setting(COMICS_KIND)?.as_deref() != Some("comic");
                comics::kind_and_direction(d.manga, default_is_manga)
            }
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO books (title, authors, series, series_index, tags, language, publisher, description,
                                identifiers, file_hash, file_size, original_name, has_cover, added_at, modified_at,
                                contributors, published, words, pages, pages_estimated, format, kind, direction, id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23,
                     MAX(COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?24), 0),
                         COALESCE((SELECT MAX(id) FROM books), 0)) + 1)",
            params![
                d.title,
                json(&d.authors),
                d.series,
                d.series_index,
                json(&d.tags),
                d.language,
                d.publisher,
                d.description,
                json(&d.identifiers),
                new.hash,
                new.file_size,
                new.original_name,
                new.has_cover,
                now(),
                now_millis(),
                json(&d.contributors),
                d.published,
                d.words,
                d.pages,
                d.pages_estimated,
                d.format,
                kind,
                direction,
                HIGHEST_ID,
            ],
        )?;
        let id = tx.last_insert_rowid();
        self.note_highest_id()?;
        // A folder no book claims would otherwise mix its files with this one's.
        self.hold_book_dir(id, "", "")?;
        let dir = book_dir(&self.root, id);
        let added = move_folder(&new.folder, &dir)
            .map_err(|e| io_err(&dir, e))
            .and_then(|()| Ok(tx.commit()?));
        if let Err(error) = added {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        let book = self.book(id)?;
        let possible_duplicate_of = self.find_similar(&book)?;
        Ok(ImportOutcome::Added {
            book,
            possible_duplicate_of,
        })
    }

    /// Deletes what imports that were cut off left behind. Another process may
    /// be importing now, so recent folders stay.
    pub(crate) fn tidy_staging(&self) {
        let Ok(left) = fs::read_dir(self.root.join(STAGING_DIR)) else {
            return;
        };
        for entry in left.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED));
            if old {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// A different book that is probably the same work: same ISBN, or same
    /// title and first author ignoring case and punctuation.
    fn find_similar(&self, book: &Book) -> Result<Option<i64>> {
        self.find_matching(&book.title, &book.authors, book.isbn(), Some(book.id))
    }

    /// Whether book `id` has the title and first author of an EPUB's metadata,
    /// ignoring case and punctuation.
    pub fn is_same_work(&self, id: i64, meta: &Metadata) -> bool {
        let title = meta.title.as_deref().unwrap_or_default();
        let key = crate::similarity_key(title, &normalize_authors(&meta.authors));
        self.book(id).is_ok_and(|book| {
            // You can type several authors as one, or a surname first.
            crate::similarity_key(&book.title, &normalize_authors(&book.authors)) == key
        })
    }

    /// A library book with the same ISBN, or the same title and first
    /// author, as an EPUB's metadata.
    pub fn find_similar_to(&self, meta: &Metadata) -> Result<Option<i64>> {
        let isbn = meta
            .identifiers
            .iter()
            .find(|i| i.scheme.as_deref() == Some("isbn"))
            .map(|i| i.value.as_str());
        let title = meta.title.as_deref().unwrap_or_default();
        self.find_matching(title, &normalize_authors(&meta.authors), isbn, None)
    }
}

/// Renames `from` to `to`, or copies it where a folder can't be renamed just
/// then, as when a virus scanner has a file in it open on Windows.
fn move_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        fs::copy(entry.path(), to.join(entry.file_name()))?;
    }
    Ok(())
}
