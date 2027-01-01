//! Bringing books that are already on a Kobo into the desktop library.
//!
//! Only reads the device. Each sideloaded EPUB is cleaned of Kobo markup,
//! added to the library (or matched to a book already there), given the
//! series Nickel shows if the EPUB has none, and recorded as a device copy so
//! it shows as "On Kobo" without being sent again. Store books are skipped:
//! they're DRM-protected and Kobo keeps them in its cloud.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use parallax_device::DeviceBook;
use parallax_device_kobo::KoboDevice;
use parallax_epub::{Epub, has_drm, strip_kobo_markup};
use parallax_library::{ImportOutcome, Library, LibraryHandle, SnapshotOp, StagedBook, stage};
use parallax_types::{BookId, ContentId, DevicePath, DeviceSerial};

use crate::device_books::{DeviceImport, DeviceImportOutcome};
use crate::ingest;
use crate::kobo::Error;

/// Imports `content_ids` (all books when `None`) from `device` into
/// `library`. `on_progress(index, total, title)` is called before each book.
pub fn import_from_device(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    content_ids: Option<&[ContentId]>,
    mut on_progress: impl FnMut(usize, usize, &str),
) -> Result<Vec<DeviceImportOutcome>, Error> {
    let books: Vec<DeviceBook> = device
        .open_db()?
        .books()?
        .into_iter()
        .filter(|b| content_ids.is_none_or(|ids| ids.contains(&b.id)))
        .collect();
    let serial = device.version().serial.clone();
    let state = device.parallax_state();
    let managed_ids: HashMap<&ContentId, BookId> = state
        .books
        .iter()
        .filter_map(|b| Some((&b.content_id, b.library_book?)))
        .collect();
    let existing_content_ids: HashSet<ContentId> = library
        .with(|library| library.device_copies(&serial))?
        .into_iter()
        .map(|c| c.content_id)
        .collect();
    let total = books.len();
    // Only adds books, so worth doing without a snapshot if one can't be made.
    if total > 0 {
        let _ =
            library.with(|l| l.snapshot(SnapshotOp::KoboImport, Some(&format!("{total} books"))));
    }
    Ok(books
        .into_iter()
        .enumerate()
        .map(|(i, book)| {
            on_progress(i + 1, total, &book.title);
            let managed_id = managed_ids.get(&book.id).copied();
            let result = if existing_content_ids.contains(&book.id) {
                Ok(skip("already in your library"))
            } else {
                import_one(library, device, &serial, &book, managed_id)
            };
            DeviceImportOutcome {
                content_id: book.id,
                title: book.title,
                result: result.map_err(Into::into),
            }
        })
        .collect())
}

fn skip(reason: &str) -> DeviceImport {
    DeviceImport::Skipped {
        reason: reason.to_owned(),
    }
}

fn import_one(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    serial: &DeviceSerial,
    book: &DeviceBook,
    managed_id: Option<BookId>,
) -> Result<DeviceImport, ingest::Error> {
    let Some(path) = book.path.as_ref().filter(|_| book.sideloaded) else {
        return Ok(skip(
            "bought from the Kobo store (DRM-protected; it stays in your Kobo account)",
        ));
    };
    let has_ext = |ext: &str| {
        std::path::Path::new(path.as_str())
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    let is_comic = ["cbz", "cbr", "cb7"].into_iter().any(has_ext);
    if !has_ext("epub") && !is_comic {
        let ext = path.as_str().rsplit('.').next().unwrap_or_default();
        return Ok(skip(&format!("not an EPUB or comic (.{ext})")));
    }
    // Each of these is one step with the library, so that the book can't go
    // between being found or added and being linked to the copy on the Kobo.
    let link = |library: &Library, book_id: BookId| {
        library.record_device_copy(book_id, serial, path, &book.id)?;
        Ok::<_, parallax_library::Error>(DeviceImport::Linked { book_id })
    };
    let add = |library: &mut Library, staged: StagedBook| {
        let added = match staged.add_to(library)? {
            ImportOutcome::Added { book: added, .. } => added,
            ImportOutcome::AlreadyInLibrary { book: existing } => {
                return link(library, existing.id);
            }
        };
        // Nickel ignores series in sideloaded EPUBs, so a series shown on
        // the Kobo came from somewhere the EPUB doesn't record (calibre,
        // or Parallax's reconcile); keep it.
        if !is_comic
            && added.series.is_none()
            && let Some(series) = &book.series
        {
            let mut edit = added.edit();
            edit.series = Some(series.clone());
            edit.series_index.clone_from(&book.series_number);
            library.update_from_import(added.id, &edit)?;
        }
        link(library, added.id)?;
        Ok(DeviceImport::Added { book_id: added.id })
    };
    let source = device.mount().join(path);
    // Comics carry no Kobo markup, so the file is imported as it is.
    if is_comic {
        let staged = stage(library, &source)?;
        return Ok(library.with(|library| add(library, staged))?);
    }
    if has_drm(&source)? {
        return Ok(skip("DRM-protected"));
    }
    // Sent from this library before its record here was lost: Parallax's own
    // note on the device names the library book. Another library's ids mean
    // other books, and older versions reused them, so only if it's this one.
    if let Some(id) = managed_id {
        let meta = Epub::open(&source)?.metadata();
        let linked = library.with(|library| {
            let same = library.is_same_work(id, &meta);
            same.then(|| link(library, id)).transpose()
        })?;
        if let Some(linked) = linked {
            return Ok(linked);
        }
    }

    let workdir = tempfile::tempdir()?;
    let file = clean_copy(&source, path, workdir.path())?;
    let meta = Epub::open(&file)?.metadata();
    let link_similar = |library: &Library| {
        let id = library.find_similar_to(&meta)?;
        id.map(|id| link(library, id)).transpose()
    };
    if let Some(linked) = library.with(|library| link_similar(library))? {
        return Ok(linked);
    }
    let staged = stage(library, &file)?;
    // Looked for again: the same book may have been added another way since.
    Ok(library.with(|library| match link_similar(library)? {
        Some(linked) => Ok(linked),
        None => add(library, staged),
    })?)
}

/// A plain EPUB named after the device file (`Dune.kepub.epub` →
/// `Dune.epub`) in `dir`, with Kobo markup removed.
fn clean_copy(
    source: &Path,
    device_path: &DevicePath,
    dir: &Path,
) -> parallax_epub::Result<std::path::PathBuf> {
    let name = device_path.as_str().rsplit('/').next().unwrap_or_default();
    let lower = name.to_lowercase();
    let stem = [".kepub.epub", ".epub"]
        .iter()
        .find(|ext| lower.ends_with(*ext))
        .map_or(name, |ext| &name[..name.len() - ext.len()]);
    let dest = dir.join(format!("{stem}.epub"));
    strip_kobo_markup(source, &dest)?;
    Ok(dest)
}
