//! What's on a Kobo, matched with the library, and removing books from it.

use std::{collections::BTreeMap, path::Path};

use parallax_device::{DeviceBook, ReadStatus};
use parallax_device_kobo::{
    BOOKS_DIR, KoboDb, KoboDevice, ONBOARD_PREFIX, remove_book_with_progress,
};
use parallax_library::{Format, Library};

use crate::device_books::{CatalogBook, OnDevice, RemoveOutcome};
use crate::kobo::comics::{self, is_original_comic};

/// Books actually on the Kobo, including known files Nickel has yet to import.
/// Database rows without a file are left to the maintenance view.
pub fn device_catalog(
    library: &Library,
    device: &KoboDevice,
    db: &KoboDb,
) -> Result<Vec<CatalogBook>, Box<dyn std::error::Error>> {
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
            Path::new(&book.path).parent() == Some(Path::new(BOOKS_DIR))
                && book.path.ends_with(".kepub.epub")
                && book.content_id == format!("{ONBOARD_PREFIX}{}", book.path)
        })
        .map(|book| (book.content_id, (book.path, book.last_written, None)))
        .collect();
    for copy in library.device_copies(&device.version().serial)? {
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
        let (title, author, series, series_number) = if let Some(id) = book_id {
            let local = library.book(id)?;
            (
                local.title,
                (!local.authors.is_empty()).then(|| local.authors.join(", ")),
                local.series,
                local.series_index,
            )
        } else {
            let name = Path::new(&path)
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
                added: parallax_device_kobo::parse_kobo_date(Some(sent_at)),
                file_size: Some(file.len()),
            },
        });
    }
    Ok(books)
}

pub fn books_on_device(
    library: &Library,
    device: &KoboDevice,
) -> parallax_library::Result<Vec<OnDevice>> {
    let copies = library.device_copies(&device.version().serial)?;
    let target = std::cell::OnceCell::new();
    Ok(copies
        .into_iter()
        .filter(|c| device.mount().join(&c.device_path).is_file())
        .filter_map(|c| {
            let book = library.book(c.book_id).ok()?;
            // A comic on the Kobo as its original CBZ only takes edited
            // details, so comic page settings don't make it out of date.
            let original_comic = is_original_comic(&book, &c.device_path);
            Some(OnDevice {
                stale: book.modified_at > c.sent_at
                    || (book.format == Format::Cbz
                        && !original_comic
                        && target
                            .get_or_init(|| comics::target(library, device))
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
        .collect())
}

/// Removes books from the device in one backed-up write session. The library
/// keeps the last known paths so a backup can make restored copies visible
/// again. Returns individual outcomes once the write session closes successfully.
pub fn remove_from_device(
    library: Option<&Library>,
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[String],
) -> parallax_device_kobo::Result<Vec<RemoveOutcome>> {
    remove_from_device_with_progress(library, device, backup_root, content_ids, |_, _, _| {})
}

/// Reports completed removals, batch size and the fraction of the current book saved.
pub fn remove_from_device_with_progress(
    library: Option<&Library>,
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[String],
    mut progress: impl FnMut(usize, usize, f64),
) -> parallax_device_kobo::Result<Vec<RemoveOutcome>> {
    let serial = device.version().serial.clone();
    let copies = library
        .and_then(|l| l.device_copies(&serial).ok())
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
            .map_err(|e| e.to_string());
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
