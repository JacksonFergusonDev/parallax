//! What's on a Kobo, matched with the library, and removing books from it.

use std::{collections::BTreeMap, path::Path};

use parallax_device::{DeviceBook, ReadStatus};
use parallax_device_kobo::{
    BOOKS_DIR, KoboDb, KoboDevice, onboard_content_id, remove_book_with_progress,
};
use parallax_library::{Format, LibraryHandle};
use parallax_types::{ContentId, Timestamp};

use crate::comics::ComicTarget;
use crate::device_books::{CatalogBook, OnDevice, RemoveOutcome};
use crate::kobo::Error;
use crate::kobo::comics::{self, is_original_comic};

/// Books actually on the Kobo, including known files Nickel has yet to import.
/// Database rows without a file are left to the maintenance view.
pub fn device_catalog(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    db: &KoboDb,
) -> Result<Vec<CatalogBook>, Error> {
    let mut books: Vec<_> = db
        .books()?
        .into_iter()
        .filter(|b| {
            b.path
                .as_ref()
                .is_none_or(|path| device.mount().join(path).is_file())
        })
        .map(|book| CatalogBook {
            book,
            pending_import: false,
        })
        .collect();
    // A send remains on the Kobo even if its library book has since been removed.
    let mut candidates: BTreeMap<_, _> = device
        .managed_books()
        .unwrap_or_default()
        .into_iter()
        .filter(|book| {
            Path::new(book.path.as_str()).parent() == Some(Path::new(BOOKS_DIR))
                && book.path.as_str().ends_with(".kepub.epub")
                && book.content_id == onboard_content_id(&book.path)
        })
        .map(|book| {
            (
                book.content_id,
                (book.path, Timestamp::from(book.last_written), None),
            )
        })
        .collect();
    for copy in library.with(|library| library.device_copies(&device.version().serial))? {
        candidates.insert(
            copy.content_id,
            (copy.device_path, copy.sent_at, Some(copy.book_id)),
        );
    }
    if candidates.is_empty() {
        return Ok(books);
    }
    let imported = db.sideloaded_ids()?;
    let memberships = db.memberships()?;
    for (content_id, (path, sent_at, book_id)) in candidates {
        if imported.contains(&content_id) {
            continue;
        }
        let Ok(file) = device.mount().join(&path).metadata() else {
            continue;
        };
        if !file.is_file() {
            continue;
        }
        // A book removed just now is like one removed after it was sent.
        let local = book_id.and_then(|id| library.with(|library| library.book(id).ok()));
        let (title, author, series, series_number) = if let Some(local) = local {
            (
                local.title,
                (!local.authors.is_empty()).then(|| local.authors.join(", ")),
                local.series,
                local.series_index,
            )
        } else {
            let name = Path::new(path.as_str())
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            (
                name.strip_suffix(".kepub.epub").unwrap_or(&name).to_owned(),
                None,
                None,
                None,
            )
        };
        books.push(CatalogBook {
            pending_import: true,
            book: DeviceBook {
                collections: memberships.get(&content_id).cloned().unwrap_or_default(),
                id: content_id,
                title,
                author,
                path: Some(path),
                sideloaded: true,
                series,
                series_number,
                read_status: ReadStatus::Unread,
                percent_read: 0,
                last_read: None,
                reading_time_secs: None,
                added: parallax_device_kobo::parse_kobo_date(Some(sent_at.as_str().to_owned())),
                file_size: Some(file.len()),
            },
        });
    }
    Ok(books)
}

pub fn books_on_device(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_library::Result<Vec<OnDevice>> {
    let copies = library.with(|library| library.device_copies(&device.version().serial))?;
    let present: Vec<_> = copies
        .into_iter()
        .filter(|c| device.mount().join(&c.device_path).is_file())
        .collect();
    let screen = device.version().screen(device.mount());
    let target = std::cell::OnceCell::new();
    Ok(library.with(|library| {
        present
            .into_iter()
            .filter_map(|c| {
                let book = library.book(c.book_id).ok()?;
                // A comic on the Kobo as its original CBZ only takes edited
                // details, so comic page settings don't make it out of date.
                let original_comic = is_original_comic(&book, &c.device_path);
                Some(OnDevice {
                    stale: c.is_behind(&book.modified_at)
                        || (book.format == Format::Cbz
                            && !original_comic
                            && target
                                .get_or_init(|| ComicTarget::for_screen(library, screen))
                                .as_ref()
                                .is_ok_and(|target| {
                                    c.comic_profile.as_deref()
                                        != Some(&comics::fingerprint(target, &book))
                                })),
                    original_comic,
                    book_id: c.book_id,
                    device_path: c.device_path,
                    content_id: c.content_id,
                    sent_at: c.sent_at,
                })
            })
            .collect()
    }))
}

/// Removes books from the device in one backed-up write session. The library
/// keeps the last known paths so a backup can make restored copies visible
/// again. Returns individual outcomes once the write session closes successfully.
pub fn remove_from_device(
    library: Option<&mut impl LibraryHandle>,
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[ContentId],
) -> parallax_device_kobo::Result<Vec<RemoveOutcome>> {
    remove_from_device_with_progress(library, device, backup_root, content_ids, |_, _, _| {})
}

/// Reports completed removals, batch size and the fraction of the current book saved.
pub fn remove_from_device_with_progress(
    library: Option<&mut impl LibraryHandle>,
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[ContentId],
    mut progress: impl FnMut(usize, usize, f64),
) -> parallax_device_kobo::Result<Vec<RemoveOutcome>> {
    let serial = device.version().serial.clone();
    let copies = library
        .and_then(|l| l.with(|l| l.device_copies(&serial)).ok())
        .unwrap_or_default();
    let mut writer = device.open_writer(backup_root)?;
    let total = content_ids.len();
    progress(0, total, 0.0);
    let outcomes = content_ids
        .iter()
        .enumerate()
        .map(|(index, content_id)| {
            let result = remove_book_with_progress(&mut writer, content_id, |bytes, file_size| {
                if file_size > 0 {
                    // Reserve completion for the removal after the copy is saved.
                    let fraction = (bytes as f64 / file_size as f64).min(0.99);
                    progress(index, total, fraction);
                }
            })
            .map_err(Into::into);
            progress(index + 1, total, 0.0);
            RemoveOutcome {
                content_id: content_id.clone(),
                book_id: copies
                    .iter()
                    .find(|c| &c.content_id == content_id)
                    .map(|c| c.book_id),
                result,
            }
        })
        .collect();
    writer.close()?;
    Ok(outcomes)
}
