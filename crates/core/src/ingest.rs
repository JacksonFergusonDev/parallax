//! Adding a book file to the library, whatever its format. The library stores
//! EPUBs, so Amazon books are converted on the way in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use parallax_comic::{FolderKind, chapters_to_cbz, classify_folder, folder_to_cbz};
use parallax_convert::{Converter, amazon};
use parallax_library::{
    ImportOutcome, LibraryHandle, StagedBook, file_hash, stage, stage_converted,
};

use crate::export;

mod archive;
pub use archive::is_book_archive;

/// Why a file wasn't added to the library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Comic(#[from] parallax_comic::Error),
    #[error("Choose a folder of comic pages or chapter archives: {0}")]
    ComicFolder(std::path::PathBuf),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error(transparent)]
    Convert(#[from] parallax_convert::Error),
    #[error(transparent)]
    Epub(#[from] parallax_epub::Error),
    /// Also why an archive of books couldn't be read, in words for the user.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Imports each supported book in an archive. The returned paths identify
/// members for reporting. Each book commits independently, so an unreadable
/// book or a later archive error doesn't discard earlier imports. A book new
/// to the library gets the details an exported archive's manifest records
/// for it.
pub fn import_archive(
    library: &mut impl LibraryHandle,
    converter: &dyn Converter,
    path: &Path,
    mut on_book: impl FnMut(&str),
) -> Vec<(PathBuf, Result<ImportOutcome, Error>)> {
    let manifest = export::read_manifest(path);
    let details: HashMap<&str, &export::ManifestBook> = manifest
        .iter()
        .flat_map(|m| &m.books)
        .map(|b| (b.file.as_str(), b))
        .collect();
    let mut outcomes = Vec::new();
    let result = archive::visit(path, &mut on_book, |name, staged| {
        let outcome = stage_file(library, converter, staged).and_then(|staged| {
            library.with(|library| {
                let mut outcome = staged.add_to(library)?;
                if let (ImportOutcome::Added { book, .. }, Some(entry)) =
                    (&mut outcome, details.get(name))
                {
                    // The book is in; details it can't take are left out.
                    if export::restore_details(library, book.id, entry).is_ok()
                        && let Ok(restored) = library.book(book.id)
                    {
                        *book = restored;
                    }
                }
                Ok(outcome)
            })
        });
        outcomes.push((path.join(name), outcome));
    });
    if let Err(error) = result {
        outcomes.push((path.to_path_buf(), Err(error.into())));
    }
    outcomes
}

/// Imports whatever the user chose or dropped: with `comic_folder` a folder of
/// pages or chapters as one volume, else an archive of books or one book. The
/// paths say which file each outcome is for.
pub fn import_path(
    library: &mut impl LibraryHandle,
    converter: &dyn Converter,
    path: &Path,
    comic_folder: bool,
    on_book: impl FnMut(&str),
) -> Vec<(PathBuf, Result<ImportOutcome, Error>)> {
    let result = if comic_folder {
        import_comic_folder(library, path)
    } else if is_book_archive(path) {
        return import_archive(library, converter, path, on_book);
    } else {
        import_file(library, converter, path)
    };
    vec![(path.to_owned(), result)]
}

/// Imports `path`, using `converter` to make an EPUB if it's an Amazon book.
/// A KEPUB is cleaned of Kobo markup first, so the library keeps a plain EPUB.
pub fn import_file(
    library: &mut impl LibraryHandle,
    converter: &dyn Converter,
    path: &Path,
) -> Result<ImportOutcome, Error> {
    let staged = stage_file(library, converter, path)?;
    Ok(library.with(|library| staged.add_to(library))?)
}

/// The slow part of [`import_file`], up to adding the book.
pub(crate) fn stage_file(
    library: &mut impl LibraryHandle,
    converter: &dyn Converter,
    path: &Path,
) -> Result<StagedBook, Error> {
    let kepub = is_kepub(path);
    // An unreadable file falls through for the library to report.
    if !kepub && !matches!(amazon::sniff(path), Ok(Some(_))) {
        return Ok(stage(library, path)?);
    }
    let hash = file_hash(path)?;
    if let Some(known) = StagedBook::in_library(library, &hash)? {
        return Ok(known);
    }
    let workdir = tempfile::tempdir()?;
    let epub = workdir.path().join("book.epub");
    if kepub {
        // An unreadable file falls through for the library to report.
        if parallax_epub::strip_kobo_markup(path, &epub).is_err() {
            return Ok(stage(library, path)?);
        }
    } else {
        converter.convert(path, &epub)?;
    }
    Ok(stage_converted(library, &epub, path, hash)?)
}

/// `Dune.kepub.epub` or `Dune.kepub`, as Kobos and Parallax's KEPUB export
/// name them.
fn is_kepub(path: &Path) -> bool {
    let kepub = |p: &Path| {
        p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kepub"))
    };
    kepub(path)
        || (path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
            && kepub(Path::new(path.file_stem().unwrap_or_default())))
}

/// Bundles a folder explicitly chosen as one volume and imports the resulting CBZ.
pub fn import_comic_folder(
    library: &mut impl LibraryHandle,
    path: &Path,
) -> Result<ImportOutcome, Error> {
    let kind = classify_folder(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| Error::ComicFolder(path.into()))?;
    let workdir = tempfile::tempdir()?;
    let mut file = name.to_os_string();
    file.push(".cbz");
    let cbz = workdir.path().join(file);
    match kind {
        FolderKind::Images => folder_to_cbz(path, &cbz)?,
        FolderKind::ChapterArchives => chapters_to_cbz(path, &cbz)?,
        FolderKind::Mixed | FolderKind::NotComic => return Err(Error::ComicFolder(path.into())),
    };
    let staged = stage(library, &cbz)?;
    Ok(library.with(|library| staged.add_to(library))?)
}
