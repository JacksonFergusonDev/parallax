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
use parallax_library::{ImportOutcome, Library};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceImport {
    /// Added as a new library book.
    Added {
        book_id: i64,
    },
    /// The library already had this book; the device copy is now linked.
    Linked {
        book_id: i64,
    },
    Skipped {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceImportOutcome {
    pub content_id: String,
    pub title: String,
    pub result: Result<DeviceImport, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Device(#[from] parallax_device_kobo::Error),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
}

/// Imports `content_ids` (all books when `None`) from `device` into
/// `library`. `on_progress(index, total, title)` is called before each book.
pub fn import_from_device(
    library: &mut Library,
    device: &KoboDevice,
    content_ids: Option<&[String]>,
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
    let managed_ids: HashMap<&str, i64> = state
        .books
        .iter()
        .filter_map(|b| Some((b.content_id.as_str(), b.library_book?)))
        .collect();
    let mut existing_content_ids: HashSet<String> = library
        .device_copies(&serial)?
        .into_iter()
        .map(|c| c.content_id)
        .collect();
    let total = books.len();
    // Only adds books, so worth doing without a snapshot if one can't be made.
    if total > 0 {
        let _ = library.snapshot("kobo-import", Some(&format!("{total} books")));
    }
    Ok(books
        .into_iter()
        .enumerate()
        .map(|(i, book)| {
            on_progress(i + 1, total, &book.title);
            let managed_id = managed_ids.get(book.id.as_str()).copied();
            let result = import_one(
                library,
                device,
                &serial,
                &book,
                managed_id,
                &mut existing_content_ids,
            );
            DeviceImportOutcome {
                content_id: book.id,
                title: book.title,
                result,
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
    library: &mut Library,
    device: &KoboDevice,
    serial: &str,
    book: &DeviceBook,
    managed_id: Option<i64>,
    existing_content_ids: &mut HashSet<String>,
) -> Result<DeviceImport, String> {
    if existing_content_ids.contains(&book.id) {
        return Ok(skip("already in your library"));
    }
    let Some(path) = book.path.as_deref().filter(|_| book.sideloaded) else {
        return Ok(skip(
            "bought from the Kobo store (DRM-protected; it stays in your Kobo account)",
        ));
    };
    let has_ext = |ext: &str| {
        std::path::Path::new(path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    let is_comic = ["cbz", "cbr", "cb7"].into_iter().any(has_ext);
    if !has_ext("epub") && !is_comic {
        let ext = path.rsplit('.').next().unwrap_or_default();
        return Ok(skip(&format!("not an EPUB or comic (.{ext})")));
    }
    let mut link = |library: &Library, book_id: i64| -> Result<(), String> {
        library
            .record_device_copy(book_id, serial, path, &book.id)
            .map_err(|e| e.to_string())?;
        existing_content_ids.insert(book.id.clone());
        Ok(())
    };
    // Comics carry no Kobo markup, so the file is imported as it is.
    if is_comic {
        let source = device.mount().join(path);
        let (book_id, added) = match library.import(&source).map_err(|e| e.to_string())? {
            ImportOutcome::Added { book: added, .. } => (added.id, true),
            ImportOutcome::AlreadyInLibrary { book: existing } => (existing.id, false),
        };
        link(library, book_id)?;
        return Ok(if added {
            DeviceImport::Added { book_id }
        } else {
            DeviceImport::Linked { book_id }
        });
    }
    // Sent from this library on another computer, or before its record here
    // was lost: Parallax's own note on the device names the library book.
    if let Some(id) = managed_id.filter(|&id| library.book(id).is_ok()) {
        link(library, id)?;
        return Ok(DeviceImport::Linked { book_id: id });
    }

    let source = device.mount().join(path);
    if has_drm(&source).map_err(|e| e.to_string())? {
        return Ok(skip("DRM-protected"));
    }
    let workdir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = clean_copy(&source, path, workdir.path())?;
    let meta = Epub::open(&file).map_err(|e| e.to_string())?.metadata();
    if let Some(id) = library.find_similar_to(&meta).map_err(|e| e.to_string())? {
        link(library, id)?;
        return Ok(DeviceImport::Linked { book_id: id });
    }

    let (book_id, added) = match library.import(&file).map_err(|e| e.to_string())? {
        ImportOutcome::Added { book: added, .. } => {
            // Nickel ignores series in sideloaded EPUBs, so a series shown on
            // the Kobo came from somewhere the EPUB doesn't record (calibre,
            // or Parallax's reconcile); keep it.
            if added.series.is_none()
                && let Some(series) = &book.series
            {
                let mut edit = added.edit();
                edit.series = Some(series.clone());
                edit.series_index.clone_from(&book.series_number);
                library
                    .update_from_import(added.id, &edit)
                    .map_err(|e| e.to_string())?;
            }
            (added.id, true)
        }
        ImportOutcome::AlreadyInLibrary { book: existing } => (existing.id, false),
    };
    link(library, book_id)?;
    Ok(if added {
        DeviceImport::Added { book_id }
    } else {
        DeviceImport::Linked { book_id }
    })
}

/// A plain EPUB named after the device file (`Dune.kepub.epub` →
/// `Dune.epub`) in `dir`, with Kobo markup removed.
fn clean_copy(source: &Path, device_path: &str, dir: &Path) -> Result<std::path::PathBuf, String> {
    let name = device_path.rsplit('/').next().unwrap_or(device_path);
    let lower = name.to_lowercase();
    let stem = [".kepub.epub", ".epub"]
        .iter()
        .find(|ext| lower.ends_with(*ext))
        .map_or(name, |ext| &name[..name.len() - ext.len()]);
    let dest = dir.join(format!("{stem}.epub"));
    strip_kobo_markup(source, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}
