//! Library workflows for Kindles: listing what's on one, sending and
//! updating library books as AZW3, removing them, adding books from the
//! Kindle to the library, and copying reading progress and highlights back.
//!
//! A Kindle's own records (collections, read status) are out of reach, so a
//! book is identified by its path on the Kindle, which is also its
//! `content_id` in the library's device copies.

mod comics;
pub mod email;
pub mod report;

use std::collections::HashMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use parallax_convert::Converter;
use parallax_device::{DeviceBook, DeviceKind, ReadStatus};
use parallax_device_kindle::books::{self, KindleBook, MetaCache};
use parallax_device_kindle::transfer::file_name;
use parallax_device_kindle::{
    Clipping, KindleDevice, Outgoing, clippings, content_id, path_of, storage, text,
};
use parallax_library::{
    BookSource, Format, ImportOutcome, Library, LibraryHandle, Reading, SnapshotOp,
};
use parallax_types::{AnnotationKind, ContentId, DevicePath, DeviceSerial};

use crate::device_books::{
    CatalogBook, DeviceImport, DeviceImportError, DeviceImportOutcome, OnDevice, RemoveOutcome,
};
use crate::transfer::{
    Choose, ChosenBooks, Progress, SendError, SendOutcome, SentInfo, Stage, copy_progress,
    run_batch,
};

/// Percent read at which a Kindle book counts as finished. A Kindle's own
/// "read" flag lives in its database, out of reach, so this is an estimate.
const FINISHED_PERCENT: u8 = 99;

fn is_store_book(book: &KindleBook) -> bool {
    book.meta.drm || book.path.as_str().contains("-asin_")
}

/// How a Kindle book looks in the device view.
pub fn device_book(book: &KindleBook) -> DeviceBook {
    let percent = book.percent_read();
    let started = book.reading.last.is_some() || book.reading.furthest.is_some();
    let read_status = match percent {
        Some(p) if p >= FINISHED_PERCENT => ReadStatus::Finished,
        Some(p) if p > 0 || started => ReadStatus::Reading,
        _ if started => ReadStatus::Reading,
        _ => ReadStatus::Unread,
    };
    DeviceBook {
        id: content_id(&book.path),
        title: book.title(),
        author: (!book.meta.authors.is_empty()).then(|| book.meta.authors.join(", ")),
        path: Some(book.path.clone()),
        sideloaded: !is_store_book(book),
        series: None,
        series_number: None,
        read_status,
        percent_read: percent.unwrap_or(0),
        last_read: book
            .last_read_ms()
            .and_then(DateTime::<Utc>::from_timestamp_millis),
        reading_time_secs: book
            .reading
            .total_time_ms
            .and_then(|ms| u64::try_from(ms / 1000).ok()),
        added: book
            .meta
            .modified
            .and_then(|s| DateTime::<Utc>::from_timestamp(s, 0)),
        file_size: Some(book.meta.size),
        collections: book.collections.clone(),
    }
}

/// Every book on the Kindle, as the device view lists them.
pub fn catalog(books: &[KindleBook]) -> Vec<CatalogBook> {
    books
        .iter()
        .map(|b| CatalogBook {
            book: device_book(b),
            pending_import: false,
        })
        .collect()
}

/// Library books whose copy is on the Kindle.
pub fn books_on_device(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    books: &[KindleBook],
) -> parallax_library::Result<Vec<OnDevice>> {
    let present: std::collections::HashSet<&DevicePath> = books.iter().map(|b| &b.path).collect();
    library.with(|library| {
        Ok(library
            .device_copies(device.serial())?
            .into_iter()
            .filter(|c| present.contains(&c.device_path))
            .filter_map(|c| {
                let book = library.book(c.book_id).ok()?;
                Some(OnDevice {
                    stale: book.modified_at > c.sent_at,
                    original_comic: false,
                    book_id: c.book_id,
                    device_path: c.device_path,
                    content_id: c.content_id,
                    sent_at: c.sent_at,
                })
            })
            .collect())
    })
}

/// What sending needs from the app.
pub struct SendOptions<'a> {
    /// EPUB to AZW3, normally `ChildProcess::to_azw3`.
    pub converter: &'a dyn Converter,
    pub page_numbers: bool,
}

/// Exports a library book with its current details, converts it to AZW3 and
/// writes it to the Kindle at `file`.
fn deliver(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    options: &SendOptions,
    source: BookSource,
    file: &str,
    stage: &mut dyn FnMut(Stage<'_>),
) -> Result<SentInfo, SendError> {
    stage(&|index, total, file| Progress::Preparing { index, total, file });
    let work = tempfile::tempdir()?;
    let mut skipped_pages = Vec::new();
    let is_comic = source.book.format == Format::Cbz;
    let data = if is_comic {
        // Comics become fixed-layout AZW3 pages sized for the screen.
        let target = comics::target(library, device)?;
        let prepared = comics::prepare_azw3(&target, &source, options.converter, |page, pages| {
            stage(&|index, total, file| Progress::ProcessingComic {
                index,
                total,
                file,
                page,
                pages,
            });
        })?;
        skipped_pages.clone_from(&prepared.skipped);
        std::fs::read(prepared.path())?
    } else {
        let epub = work.path().join("book.epub");
        let azw3 = work.path().join("book.azw3");
        source.export(&epub, None)?;
        stage(&|index, total, file| Progress::Converting { index, total, file });
        options.converter.convert(&epub, &azw3)?;
        std::fs::read(&azw3)?
    };
    let cover = source.cover().ok().flatten();
    // The copy is made, so the book's own file is no longer needed.
    drop(source);
    let mut progress = copy_progress(stage);
    let sent = device.send(
        &Outgoing {
            file_name: file,
            data: &data,
            cover: cover.as_deref(),
            // A comic's pages are its page numbers.
            page_numbers: options.page_numbers && !is_comic,
        },
        &mut progress,
    )?;
    Ok(SentInfo {
        content_id: content_id(&sent.path),
        device_path: sent.path,
        bytes: data.len() as u64,
        skipped_pages,
        details_only: false,
    })
}

/// Sends library books to the Kindle as AZW3 and records each copy. The library
/// is only needed between the slow parts, to read each book and to record its
/// copy. Keep the Kindle to yourself throughout.
pub fn send_library_books(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    options: &SendOptions,
    books: impl Choose,
    on_progress: impl FnMut(Progress),
) -> Vec<SendOutcome> {
    let ChosenBooks { books, hold: _hold } = books.choose(library);
    let serial = device.serial().clone();
    let existing = library
        .with(|library| library.device_copies(&serial))
        .unwrap_or_default();
    run_batch(books, on_progress, |label, key, stage| {
        let id = key.id;
        let result = (|| {
            device.check_connected()?;
            let source = library.with(|library| library.source_of(&key))?;
            let storage = device.storage();
            if let Some(copy) = existing
                .iter()
                .find(|c| c.book_id == id && storage.size(&c.device_path).ok().flatten().is_some())
            {
                return Err(SendError::AlreadySent {
                    device: DeviceKind::Kindle,
                    path: copy.device_path.clone(),
                });
            }
            let name = file_name(&source.book.title, &source.book.authors, "azw3");
            let path = storage::join(&[parallax_device_kindle::DOCUMENTS_DIR, &name]);
            if storage.size(&path)?.is_some() {
                return Err(SendError::PathTaken {
                    device: DeviceKind::Kindle,
                    path,
                });
            }
            let version = source.version();
            let sent = deliver(library, device, options, source, &name, stage)?;
            library.with(|library| {
                library.record_sent(&version, &serial, &sent.device_path, &sent.content_id, None)
            })?;
            Ok(sent)
        })();
        SendOutcome {
            source: label.to_owned(),
            book_id: Some(id),
            result,
        }
    })
}

/// Sends library books again over their copies on the Kindle, keeping each
/// file name so the Kindle keeps its place and highlights.
pub fn update_on_device(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    options: &SendOptions,
    books: impl Choose,
    on_progress: impl FnMut(Progress),
) -> Vec<SendOutcome> {
    let ChosenBooks { books, hold: _hold } = books.choose(library);
    let serial = device.serial().clone();
    let copies = library
        .with(|library| library.device_copies(&serial))
        .unwrap_or_default();
    run_batch(books, on_progress, |label, key, stage| {
        let id = key.id;
        let result = (|| {
            device.check_connected()?;
            let source = library.with(|library| library.source_of(&key))?;
            let copy = copies
                .iter()
                .find(|c| c.book_id == id)
                .ok_or(SendError::NotOnDevice(DeviceKind::Kindle))?;
            let (_, name) = storage::split(&copy.device_path);
            if books::extension(&copy.device_path) != "azw3" {
                return Err(SendError::NotReplaceable(copy.device_path.clone()));
            }
            let version = source.version();
            let sent = deliver(library, device, options, source, name, stage)?;
            library.with(|library| {
                library.record_sent(&version, &serial, &sent.device_path, &sent.content_id, None)
            })?;
            Ok(sent)
        })();
        SendOutcome {
            source: label.to_owned(),
            book_id: Some(id),
            result,
        }
    })
}

/// Removes books (by path) from the Kindle and forgets their library copies.
pub fn remove_from_device(
    mut library: Option<&mut impl LibraryHandle>,
    device: &KindleDevice,
    content_ids: &[ContentId],
    mut progress: impl FnMut(usize, usize),
) -> Vec<RemoveOutcome> {
    let (copies, _hold) = library
        .as_mut()
        .map(|l| l.with(|l| (l.device_copies(device.serial()), l.hold_ids())))
        .unzip();
    let copies = copies.and_then(Result::ok).unwrap_or_default();
    let total = content_ids.len();
    progress(0, total);
    content_ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let path = path_of(id);
            let book_id = copies
                .iter()
                .find(|c| c.device_path == path)
                .map(|c| c.book_id);
            let result = device.remove(&path).map_err(Into::into);
            if result.is_ok()
                && let (Some(library), Some(book)) = (library.as_mut(), book_id)
            {
                let _ = library.with(|l| l.remove_device_copy(book, device.serial()));
            }
            progress(i + 1, total);
            RemoveOutcome {
                content_id: id.clone(),
                book_id,
                result,
            }
        })
        .collect()
}

fn skip(reason: &str) -> DeviceImport {
    DeviceImport::Skipped {
        reason: reason.to_owned(),
    }
}

/// Adds books from the Kindle (all when `content_ids` is `None`) to the library.
/// `converter` turns Amazon formats into EPUB. Only reads the Kindle.
pub fn import_from_device(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    books: &[KindleBook],
    content_ids: Option<&[ContentId]>,
    converter: &dyn Converter,
    mut on_progress: impl FnMut(usize, usize, &str),
) -> Vec<DeviceImportOutcome> {
    let chosen: Vec<&KindleBook> = books
        .iter()
        .filter(|b| content_ids.is_none_or(|ids| ids.contains(&content_id(&b.path))))
        .collect();
    let total = chosen.len();
    if total > 0 {
        let _ =
            library.with(|l| l.snapshot(SnapshotOp::KindleImport, Some(&format!("{total} books"))));
    }
    chosen
        .into_iter()
        .enumerate()
        .map(|(i, book)| {
            let title = book.title();
            on_progress(i + 1, total, &title);
            DeviceImportOutcome {
                content_id: content_id(&book.path),
                result: import_one(library, device, book, converter),
                title,
            }
        })
        .collect()
}

fn import_one(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    book: &KindleBook,
    converter: &dyn Converter,
) -> Result<DeviceImport, DeviceImportError> {
    let serial = device.serial();
    let copies = library.with(|library| library.device_copies(serial))?;
    let content_id = content_id(&book.path);
    if copies.iter().any(|c| c.content_id == content_id) {
        return Ok(skip("already in your library"));
    }
    if is_store_book(book) {
        return Ok(skip(
            "bought from the Kindle Store (DRM-protected; it stays in your Amazon account)",
        ));
    }
    let ext = book.extension();
    if !parallax_convert::amazon::EXTENSIONS.contains(&ext.as_str()) {
        return Ok(skip(&format!(
            "not a Kindle book Parallax can add (.{ext})"
        )));
    }
    let work = tempfile::tempdir()?;
    let (_, name) = storage::split(&book.path);
    let local = work.path().join(name);
    let data = device.read(&book.path)?;
    std::fs::write(&local, data)?;
    let staged = crate::ingest::stage_file(library, converter, &local)?;
    let (book_id, added) = library.with(|library| {
        let (book_id, added) = match staged.add_to(library)? {
            ImportOutcome::Added { book: added, .. } => (added.id, true),
            ImportOutcome::AlreadyInLibrary { book: existing } => (existing.id, false),
        };
        library.record_device_copy(book_id, serial, &book.path, &content_id)?;
        Ok::<_, parallax_library::Error>((book_id, added))
    })?;
    Ok(if added {
        DeviceImport::Added { book_id }
    } else {
        DeviceImport::Linked { book_id }
    })
}

/// Copies reading progress from the Kindle into the library for books sent
/// from it. Returns how many changed.
pub fn sync_reading(library: &Library, device: &KindleDevice, books: &[KindleBook]) -> usize {
    let serial = device.serial().clone();
    let copies = library.device_copies(&serial).unwrap_or_default();
    let by_path: HashMap<&DevicePath, &KindleBook> = books.iter().map(|b| (&b.path, b)).collect();
    let mut changed = 0;
    for copy in &copies {
        let Some(book) = by_path.get(&copy.device_path) else {
            continue;
        };
        let shown = device_book(book);
        let last_read = shown.last_read.map(|d| d.to_rfc3339());
        let unchanged = library
            .reading(copy.book_id)
            .ok()
            .flatten()
            .is_some_and(|r| {
                r.device_serial == serial
                    && r.status == shown.read_status
                    && r.percent == shown.percent_read
                    && r.last_read == last_read
                    && r.time_spent_secs == shown.reading_time_secs
            });
        if !unchanged
            && library
                .record_reading(
                    copy.book_id,
                    &Reading {
                        device_serial: serial.clone(),
                        status: shown.read_status,
                        percent: shown.percent_read,
                        last_read,
                        time_spent_secs: shown.reading_time_secs,
                        chapter: None,
                        seen_at: String::new(),
                    },
                )
                .is_ok()
        {
            changed += 1;
        }
    }
    changed
}

/// "Monday, 3 November 2025 21:04:10" (and the US order) as RFC 3339.
fn clipping_date(added: &str) -> Option<String> {
    let formats = [
        "%A, %d %B %Y %H:%M:%S",
        "%A, %B %d, %Y %I:%M:%S %p",
        "%A, %B %d, %Y %H:%M:%S",
        "%A, %d %B %Y %I:%M:%S %p",
    ];
    formats
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(added.trim(), f).ok())
        .map(|d| d.and_utc().to_rfc3339())
}

fn same_title(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

fn annotation(serial: &DeviceSerial, clip: &Clipping) -> parallax_library::Annotation {
    let text = (!clip.text.is_empty()).then(|| clip.text.clone());
    let (text, note) = if clip.kind == AnnotationKind::Note {
        (None, text)
    } else {
        (text, None)
    };
    parallax_library::Annotation {
        id: clippings::id(clip),
        device_serial: serial.clone(),
        source: DeviceKind::Kindle,
        kind: clip.kind,
        text,
        note,
        chapter: clip.page.as_ref().map(|p| format!("Page {p}")),
        position: f64::from(clip.location.unwrap_or(0)),
        created: clip.added.as_deref().and_then(clipping_date),
        modified: None,
        on_device: true,
        reader_location: None,
    }
}

/// Highlights, notes and bookmarks the book's KRDS sidecar holds that
/// `My Clippings.txt` doesn't, such as ones made before the file was
/// cleared, or in a language whose clippings can't be told apart. KRDS
/// gives positions only, so a highlight's text is read from the book on the
/// Kindle, once: later syncs reuse the text the library already has.
fn krds_annotations(
    device: &KindleDevice,
    book: &KindleBook,
    serial: &DeviceSerial,
    clips: &[&Clipping],
    known: &[parallax_library::Annotation],
) -> Vec<parallax_library::Annotation> {
    let mut book_text: Option<Option<Vec<u8>>> = None;
    let mut out = Vec::new();
    for a in &book.reading.annotations {
        let Some(kind) = a.kind.in_library() else {
            continue;
        };
        // KFX positions aren't byte offsets; only MOBI and KF8 ones are.
        let (Ok(start), Ok(end)) = (a.start.trim().parse::<u64>(), a.end.trim().parse::<u64>())
        else {
            continue;
        };
        let location = text::location(start);
        let in_clippings = clips
            .iter()
            .any(|c| c.kind == kind && c.location.is_some_and(|l| l.abs_diff(location) <= 1));
        if in_clippings {
            continue;
        }
        let id = a.id();
        let text = if kind == AnnotationKind::Highlight {
            known
                .iter()
                .find(|k| k.id == id && k.device_serial == *serial)
                .and_then(|k| k.text.clone())
                .or_else(|| {
                    book_text
                        .get_or_insert_with(|| {
                            device.read(&book.path).ok().and_then(|b| text::extract(&b))
                        })
                        .as_deref()
                        .and_then(|t| text::passage(t, start, end))
                })
        } else {
            None
        };
        out.push(parallax_library::Annotation {
            id,
            device_serial: serial.clone(),
            source: DeviceKind::Kindle,
            kind,
            text,
            note: a.note.clone(),
            chapter: None,
            position: f64::from(location),
            created: a
                .created_ms
                .and_then(DateTime::<Utc>::from_timestamp_millis)
                .map(|d| d.to_rfc3339()),
            modified: None,
            on_device: true,
            reader_location: None,
        });
    }
    out
}

/// Copies highlights, notes and bookmarks into the library for books sent
/// from it: from `My Clippings.txt`, matching entries by title, then any
/// more the book's KRDS sidecar holds. Returns how many were new or changed.
pub fn sync_annotations(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    books: &[KindleBook],
) -> parallax_device_kindle::Result<usize> {
    let serial = device.serial().clone();
    // Held so that no book here goes, or gives its id to another, before its
    // annotations are saved.
    let (copies, _hold) = library.with(|library| {
        let copies = library.device_copies(&serial).unwrap_or_default();
        let ids = copies.iter().map(|copy| copy.book_id).collect();
        (copies, library.hold_files(ids))
    });
    if copies.is_empty() {
        return Ok(0);
    }
    let clips = device.clippings()?;
    let mut changed = 0;
    for copy in &copies {
        let Some(book) = books.iter().find(|b| b.path == copy.device_path) else {
            continue;
        };
        let (title, known) = library.with(|library| {
            (
                library.book(copy.book_id).ok().map(|b| b.title),
                library.annotations(copy.book_id).unwrap_or_default(),
            )
        });
        let titles = [Some(book.title()), title];
        let book_clips: Vec<&Clipping> = clips
            .iter()
            .filter(|c| titles.iter().flatten().any(|t| same_title(t, &c.title)))
            .collect();
        let mut items: Vec<_> = book_clips.iter().map(|c| annotation(&serial, c)).collect();
        items.extend(krds_annotations(device, book, &serial, &book_clips, &known));
        let mut seen = std::collections::HashSet::new();
        let items: Vec<_> = items
            .into_iter()
            .filter(|a| seen.insert(a.id.clone()))
            .collect();
        changed += library
            .with(|library| library.sync_annotations(copy.book_id, &serial, &items))
            .unwrap_or(0);
    }
    Ok(changed)
}

/// What [`reconcile`] did when the Kindle connected.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Reconciled {
    pub thumbnails: usize,
    pub reading: usize,
    pub annotations: usize,
}

/// On connect: puts back covers Amazon replaced, then copies reading
/// progress and highlights into the library.
pub fn reconcile(
    library: &mut impl LibraryHandle,
    device: &KindleDevice,
    cache: &mut MetaCache,
) -> parallax_device_kindle::Result<Reconciled> {
    let thumbnails = device.restore_thumbnails()?;
    let books = device.books(cache)?;
    Ok(Reconciled {
        thumbnails,
        reading: library.with(|library| sync_reading(library, device, &books)),
        annotations: sync_annotations(library, device, &books)?,
    })
}

/// A book file on the computer to send as it is (already AZW3, MOBI, PDF…).
pub fn send_files(
    device: &KindleDevice,
    sources: &[std::path::PathBuf],
    page_numbers: bool,
    on_progress: impl FnMut(Progress),
) -> Vec<SendOutcome> {
    let batch = sources
        .iter()
        .map(|s| {
            let label = s
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (label, s.as_path())
        })
        .collect();
    run_batch(batch, on_progress, |_, source, stage| {
        let result = (|| {
            let ext = source
                .extension()
                .map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
            if !books::BOOK_EXTENSIONS.contains(&ext.as_str()) {
                return Err(SendError::UnsupportedFile(ext));
            }
            let data = std::fs::read(source)?;
            let stem = source.file_stem().unwrap_or_default().to_string_lossy();
            let name = file_name(&stem, &[], &ext);
            let mut progress = copy_progress(stage);
            let sent = device.send(
                &Outgoing {
                    file_name: &name,
                    data: &data,
                    cover: None,
                    page_numbers,
                },
                &mut progress,
            )?;
            Ok(SentInfo {
                content_id: content_id(&sent.path),
                device_path: sent.path,
                bytes: data.len() as u64,
                skipped_pages: Vec::new(),
                details_only: false,
            })
        })();
        SendOutcome {
            source: source.display().to_string(),
            book_id: None,
            result,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_titles() {
        assert_eq!(
            clipping_date("Monday, 3 November 2025 21:04:10").as_deref(),
            Some("2025-11-03T21:04:10+00:00")
        );
        assert_eq!(
            clipping_date("Monday, November 3, 2025 9:04:10 PM").as_deref(),
            Some("2025-11-03T21:04:10+00:00")
        );
        assert_eq!(clipping_date("lundi 3 novembre 2025"), None);
        assert!(same_title("The Enchiridion", "the enchiridion"));
        assert!(same_title("Meditations: Book 1", "Meditations — Book 1"));
        assert!(!same_title("", ""));
    }
}
