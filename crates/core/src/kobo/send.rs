//! Sending books to a Kobo: convert each EPUB to KEPUB, then copy it to the
//! device. Each book succeeds or fails on its own so one bad file doesn't stop
//! the rest.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use parallax_comic::prepare::Prepared;
use parallax_convert::{Converter, KepubOptions};
use parallax_device::DeviceKind;
use parallax_device_kobo::{
    Annotation, BOOKS_DIR, DisplayMetadata, KoboDevice, device_file_name,
    replace_book_with_progress, safe_kobo_component, update_details,
};
use parallax_epub::positions::{KoboSpanPoint, kobo_locations_match};
use parallax_library::{Book, BookSource, Format, Library, LibraryHandle};
use parallax_types::{BookId, ContentId, DevicePath};

use crate::comics::ComicTarget;
use crate::kobo::collections::{self, CollectionChange};
use crate::kobo::comics::{self, check_space, is_original_comic};
use crate::kobo::rules::{self, Trigger};
use crate::settings::{
    self, KEPUB_CSS, KEPUB_FULLSCREEN_FIXES, KEPUB_HYPHENATION, KEPUB_SMART_PUNCTUATION, KOBO_RULES,
};
use crate::transfer::{
    Choose, ChosenBooks, Progress, SendError, SendOutcome, SentInfo, Stage, copy_progress,
    run_batch,
};

/// How the library's settings say books should be converted. An unreadable
/// setting is its default.
pub fn kepub_options(library: &Library) -> KepubOptions {
    KepubOptions {
        hyphenate: match settings::read(library, KEPUB_HYPHENATION).as_deref() {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        },
        smarten_punctuation: settings::is_on(library, KEPUB_SMART_PUNCTUATION),
        fullscreen_fixes: settings::is_on(library, KEPUB_FULLSCREEN_FIXES),
        css: settings::read(library, KEPUB_CSS),
    }
}

const KEPUB_EXT: &str = ".kepub.epub";

fn kepub_named(name: &str) -> DevicePath {
    DevicePath::new(format!("{BOOKS_DIR}/{name}{KEPUB_EXT}"))
}

/// Where a loose file goes on the device: `KEpub/<file stem>.kepub.epub`.
pub fn device_path_for(source: &Path) -> DevicePath {
    let name = source.file_name().unwrap_or_default().to_string_lossy();
    let lower = name.to_lowercase();
    let stem = [
        KEPUB_EXT, ".kepub", ".epub", ".azw3", ".azw", ".mobi", ".prc", ".kfx",
    ]
    .iter()
    .find(|ext| lower.ends_with(*ext))
    .map_or(&name[..], |ext| &name[..name.len() - ext.len()]);
    kepub_named(&device_file_name(stem))
}

/// Where a library book goes on the device: `KEpub/<Title> - <Author>.kepub.epub`.
pub fn device_path_for_book(book: &Book) -> DevicePath {
    if book.format == Format::Cbz {
        let name = match (&book.series, &book.series_index) {
            (Some(series), Some(index)) => {
                let volume = index
                    .parse::<u32>()
                    .map_or_else(|_| index.clone(), |n| format!("{n:02}"));
                format!("{series} v{volume} - {}", book.title)
            }
            (Some(series), None) if series != &book.title => format!("{series} - {}", book.title),
            _ => book.title.clone(),
        };
        let name = device_file_name(&safe_kobo_component(&name));
        return kepub_named(&name);
    }
    let name = match book.authors.first() {
        Some(author) => format!("{} - {author}", book.title),
        None => book.title.clone(),
    };
    kepub_named(&device_file_name(&name))
}

/// Converts (unless already a KEPUB) and copies each of `sources` to `device`.
pub fn send_books(
    device: &KoboDevice,
    converter: &dyn Converter,
    sources: &[PathBuf],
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
            (label, s)
        })
        .collect();
    run_batch(batch, on_progress, |_, source, stage| {
        let outcome = |result| SendOutcome {
            source: source.display().to_string(),
            book_id: None,
            result,
        };
        let dest = device_path_for(source);
        let is_kepub = source.to_string_lossy().to_lowercase().ends_with(KEPUB_EXT);
        outcome(deliver(
            device, converter, source, !is_kepub, &dest, None, stage,
        ))
    })
}

/// Exports each library book with its edited metadata, converts it, copies it
/// to `device`, and records the copy in the library. [`file_sent_books`] comes
/// next.
///
/// The library is only needed between the slow parts, to read each book and to
/// record its copy. Keep the device to yourself throughout.
pub fn send_library_books(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    converter: &dyn Converter,
    books: impl Choose,
    on_progress: impl FnMut(Progress),
) -> Vec<SendOutcome> {
    let ChosenBooks { books, hold: _hold } = books.choose(library);
    let serial = device.version().serial.clone();
    // Copies already on this device, which may have a different file name if
    // the book was renamed since it was sent.
    let existing = library
        .with(|library| library.device_copies(&serial))
        .unwrap_or_default();
    let comic_target = std::cell::OnceCell::new();
    run_batch(books, on_progress, |label, key, stage| {
        let id = key.id;
        let result = (|| {
            device.check_connected()?;
            let source = library.with(|library| library.source_of(&key))?;
            if let Some(copy) = existing
                .iter()
                .find(|c| c.book_id == id && device.mount().join(&c.device_path).is_file())
            {
                return Err(SendError::AlreadySent {
                    device: DeviceKind::Kobo,
                    path: copy.device_path.clone(),
                });
            }
            let dest = device_path_for_book(&source.book);
            stage(&|index, total, file| Progress::Preparing { index, total, file });
            if device.mount().join(&dest).exists() {
                return Err(SendError::PathTaken {
                    device: DeviceKind::Kobo,
                    path: dest,
                });
            }
            device.check_writable()?;
            let upload = prepare_upload(library, device, converter, &source, &comic_target, stage)?;
            // The copy is made, so the book's own file is no longer needed.
            let version = source.version();
            drop(source);
            upload.check_space(device)?;
            let sent = device.send_file_with_progress(
                upload.path(),
                &dest,
                Some(id),
                copy_progress(stage),
            )?;
            library.with(|library| {
                library.record_sent(
                    &version,
                    &serial,
                    &sent.path,
                    &sent.content_id,
                    upload.fingerprint(),
                )
            })?;
            let sent = SentInfo {
                device_path: sent.path,
                content_id: sent.content_id,
                bytes: sent.bytes,
                skipped_pages: upload.skipped_pages(),
                details_only: false,
            };
            Ok(sent)
        })();
        SendOutcome {
            source: label.to_owned(),
            book_id: Some(id),
            result,
        }
    })
}

/// What [`file_sent_books`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Filed {
    /// Books just sent that are now in the chosen collection, including any
    /// that already were.
    pub collected: usize,
    /// Books added to collections by grouping rules.
    pub grouped: usize,
}

/// Files books after [`send_library_books`]: adds the ones that were sent to
/// `collection`, if it has a name, then runs enabled grouping rules unless
/// they're turned off in Settings. Collection rows can be written before
/// Nickel imports the books.
pub fn file_sent_books(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
    outcomes: &[SendOutcome],
    collection: Option<&str>,
) -> parallax_device_kobo::Result<Filed> {
    let mut filed = Filed::default();
    if let Some(name) = collection.filter(|n| !n.trim().is_empty()) {
        let content_ids: Vec<ContentId> = outcomes
            .iter()
            .filter_map(|o| o.result.as_ref().ok().map(|s| s.content_id.clone()))
            .collect();
        filed.collected = content_ids.len();
        if !content_ids.is_empty() {
            device.check_connected()?;
            let name = name.to_owned();
            collections::apply(
                device,
                backup_root,
                &[CollectionChange::Add { name, content_ids }],
            )?;
        }
    }
    // Rules file the new books into existing collections only.
    // If they can't be read, running them says why.
    let has_rules = library.with(|library| {
        settings::is_on(library, KOBO_RULES)
            && library
                .rules()
                .map_or(true, |rules| rules.iter().any(|rule| rule.enabled))
    });
    if has_rules {
        device.check_connected()?;
        filed.grouped = rules::run(library, device, backup_root, Trigger::Automatic)?;
    }
    Ok(filed)
}

/// Re-sends library books that are already on the device, replacing each
/// copy in place (same path, so reading progress is kept) and updating the
/// title, author and series Nickel shows. Runs in one backed-up write session.
pub fn update_on_device(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    converter: &dyn Converter,
    backup_root: &Path,
    books: impl Choose,
    on_progress: impl FnMut(Progress),
) -> parallax_device_kobo::Result<Vec<SendOutcome>> {
    let serial = device.version().serial.clone();
    let copies = library
        .with(|library| library.device_copies(&serial))
        .unwrap_or_default();
    let ChosenBooks { books, hold: _hold } = books.choose(library);
    let bookmarks = device.open_db()?.bookmarked_chapters()?;
    let mut writer = device.open_writer(backup_root)?;
    let comic_target = std::cell::OnceCell::new();
    let outcomes = run_batch(books, on_progress, |label, key, stage| {
        let id = key.id;
        let result = (|| {
            device.check_connected()?;
            let copy = copies
                .iter()
                .find(|c| c.book_id == id && device.mount().join(&c.device_path).is_file())
                .ok_or(SendError::NotOnDevice(DeviceKind::Kobo))?;
            let source = library.with(|library| library.source_of(&key))?;
            let version = source.version();
            let book = &source.book;
            let meta = DisplayMetadata {
                title: book.title.clone(),
                author: (!book.authors.is_empty()).then(|| book.authors.join(", ")),
                series: book.series.clone(),
                series_number: book.series.as_ref().and(book.series_index.clone()),
            };
            if is_original_comic(book, &copy.device_path) {
                // Preparing the comic would give it a new path, which Nickel
                // sees as a new book with no reading position. Update only
                // what Nickel shows and leave the file as it is.
                if !update_details(&mut writer, &copy.device_path, &meta)? {
                    return Err(SendError::NotImportedByKobo);
                }
                library.with(|library| {
                    library.record_sent(
                        &version,
                        &serial,
                        &copy.device_path,
                        &copy.content_id,
                        None,
                    )
                })?;
                return Ok(SentInfo {
                    device_path: copy.device_path.clone(),
                    content_id: copy.content_id.clone(),
                    bytes: 0,
                    skipped_pages: Vec::new(),
                    details_only: true,
                });
            }
            stage(&|index, total, file| Progress::Preparing { index, total, file });
            let upload = prepare_upload(library, device, converter, &source, &comic_target, stage)?;
            drop(source);
            let bytes = upload.check_space(device)?;
            let annotations = device
                .open_db()
                .and_then(|db| db.annotations(Some(&copy.content_id)))?;
            check_replacement_locations(
                &device.mount().join(&copy.device_path),
                upload.path(),
                bookmarks.get(&copy.content_id).map(String::as_str),
                &annotations,
            )?;
            replace_book_with_progress(
                &mut writer,
                upload.path(),
                &copy.device_path,
                &meta,
                copy_progress(stage),
            )?;
            library.with(|library| {
                library.record_sent(
                    &version,
                    &serial,
                    &copy.device_path,
                    &copy.content_id,
                    upload.fingerprint(),
                )
            })?;
            Ok(SentInfo {
                device_path: copy.device_path.clone(),
                content_id: copy.content_id.clone(),
                bytes,
                skipped_pages: upload.skipped_pages(),
                details_only: false,
            })
        })();
        SendOutcome {
            source: label.to_owned(),
            book_id: Some(id),
            result,
        }
    });
    let closed = writer.close();
    // If it was unplugged, the books say which were updated before that.
    let gone = |o: &SendOutcome| {
        matches!(
            o.result,
            Err(SendError::Kobo(parallax_device_kobo::Error::Disconnected))
        )
    };
    // If it's back, closing may have failed for another reason.
    if !outcomes.iter().any(gone) || device.check_connected().is_ok() {
        closed?;
    }
    Ok(outcomes)
}

fn check_replacement_locations(
    old: &Path,
    new: &Path,
    bookmark: Option<&str>,
    annotations: &[Annotation],
) -> Result<(), SendError> {
    if replacement_locations_match(old, new, bookmark, annotations)
        || same_file_bytes(old, new).unwrap_or(false)
    {
        return Ok(());
    }
    Err(SendError::WouldMovePlace)
}

fn replacement_locations_match(
    old: &Path,
    new: &Path,
    bookmark: Option<&str>,
    annotations: &[Annotation],
) -> bool {
    let mut locations = Vec::new();
    if let Some(bookmark) = bookmark {
        if let Some((chapter, fragment)) = bookmark.split_once('#') {
            let Some(point) = KoboSpanPoint::from_fragment(fragment) else {
                return false;
            };
            locations.push((chapter, Some(point)));
        } else {
            locations.push((bookmark, None));
        }
    }
    for annotation in annotations {
        let Some(range) = annotation.span_range.as_ref() else {
            return false;
        };
        for (span, offset) in [
            (range.start.as_str(), range.start_offset),
            (range.end.as_str(), range.end_offset),
        ] {
            locations.push((range.chapter.as_str(), Some(KoboSpanPoint { span, offset })));
        }
    }
    kobo_locations_match(old, new, &locations).unwrap_or(false)
}

/// An identical file preserves even addresses Parallax cannot interpret.
fn same_file_bytes(old: &Path, new: &Path) -> io::Result<bool> {
    let (mut old, mut new) = (File::open(old)?, File::open(new)?);
    if old.metadata()?.len() != new.metadata()?.len() {
        return Ok(false);
    }
    let (mut before, mut after) = ([0; 8192], [0; 8192]);
    loop {
        let count = old.read(&mut before)?;
        if count == 0 {
            return Ok(new.read(&mut after)? == 0);
        }
        new.read_exact(&mut after[..count])?;
        if before[..count] != after[..count] {
            return Ok(false);
        }
    }
}

enum Upload {
    Comic(Prepared, String),
    Epub {
        _work: tempfile::TempDir,
        path: PathBuf,
    },
}

impl Upload {
    fn path(&self) -> &Path {
        match self {
            Self::Comic(prepared, _) => prepared.path(),
            Self::Epub { path, .. } => path,
        }
    }

    fn skipped_pages(&self) -> Vec<String> {
        match self {
            Self::Comic(prepared, _) => prepared.skipped.clone(),
            Self::Epub { .. } => Vec::new(),
        }
    }

    fn fingerprint(&self) -> Option<&str> {
        match self {
            Self::Comic(_, hash) => Some(hash),
            Self::Epub { .. } => None,
        }
    }

    fn check_space(&self, device: &KoboDevice) -> Result<u64, SendError> {
        match self {
            Self::Comic(prepared, _) => check_space(device, prepared.path()),
            Self::Epub { path, .. } => Ok(std::fs::metadata(path).map_or(0, |m| m.len())),
        }
    }
}

/// How to prepare comics and covers for this Kobo, worked out once in a batch.
fn comic_target<'a>(
    cell: &'a std::cell::OnceCell<ComicTarget>,
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_library::Result<&'a ComicTarget> {
    if let Some(target) = cell.get() {
        return Ok(target);
    }
    let target = comics::target(library, device)?;
    Ok(cell.get_or_init(|| target))
}

fn prepare_upload(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    converter: &dyn Converter,
    source: &BookSource,
    target: &std::cell::OnceCell<ComicTarget>,
    stage: &mut dyn FnMut(Stage<'_>),
) -> Result<Upload, SendError> {
    if source.book.format == Format::Cbz {
        let target = comic_target(target, library, device)?;
        let prepared = comics::prepare_kepub(target, source, converter, |page, pages| {
            stage(&|index, total, file| Progress::ProcessingComic {
                index,
                total,
                file,
                page,
                pages,
            });
        })?;
        let fingerprint = comics::fingerprint(target, &source.book);
        return Ok(Upload::Comic(prepared, fingerprint));
    }
    let work = tempfile::tempdir()?;
    let exported = work.path().join("book.epub");
    let path = work.path().join(format!("book{KEPUB_EXT}"));
    // The cover is sized for the screen. Without the screen it goes as it is.
    let target = comic_target(target, library, device).ok();
    let fit = |cover: &parallax_epub::Cover| target?.fit_cover(cover);
    source.export(&exported, Some(&fit))?;
    stage(&|index, total, file| Progress::Converting { index, total, file });
    converter.convert(&exported, &path)?;
    Ok(Upload::Epub { _work: work, path })
}

fn deliver(
    device: &KoboDevice,
    converter: &dyn Converter,
    epub: &Path,
    convert: bool,
    dest: &DevicePath,
    library_book: Option<BookId>,
    stage: &mut dyn FnMut(Stage<'_>),
) -> Result<SentInfo, SendError> {
    device.check_connected()?;
    if device.mount().join(dest).exists() {
        return Err(SendError::PathTaken {
            device: DeviceKind::Kobo,
            path: dest.clone(),
        });
    }
    let workdir = tempfile::tempdir()?;
    let upload = if convert {
        stage(&|index, total, file| Progress::Converting { index, total, file });
        let out = workdir.path().join(format!("book{KEPUB_EXT}"));
        converter.convert(epub, &out)?;
        out
    } else {
        epub.to_path_buf()
    };
    let sent = device.send_file_with_progress(&upload, dest, library_book, copy_progress(stage))?;
    Ok(SentInfo {
        device_path: sent.path,
        content_id: sent.content_id,
        bytes: sent.bytes,
        skipped_pages: Vec::new(),
        details_only: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kepub_options_follow_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        assert_eq!(kepub_options(&library), KepubOptions::default());
        library.set_setting(KEPUB_HYPHENATION, Some("off")).unwrap();
        library
            .set_setting(KEPUB_SMART_PUNCTUATION, Some("on"))
            .unwrap();
        library
            .set_setting(KEPUB_CSS, Some("p { margin: 0 }"))
            .unwrap();
        assert_eq!(
            kepub_options(&library),
            KepubOptions {
                hyphenate: Some(false),
                smarten_punctuation: true,
                fullscreen_fixes: false,
                css: Some("p { margin: 0 }".to_owned()),
            }
        );
    }

    #[test]
    fn identical_replacement_preserves_an_unsupported_bookmark() {
        let old = tempfile::NamedTempFile::new().unwrap();
        let new = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(old.path(), b"same bytes").unwrap();
        std::fs::write(new.path(), b"same bytes").unwrap();
        let bookmark = Some("chapter.xhtml#point(/1/2/1:7)");
        assert!(check_replacement_locations(old.path(), new.path(), bookmark, &[]).is_ok());
        std::fs::write(new.path(), b"new bytes!").unwrap();
        assert!(check_replacement_locations(old.path(), new.path(), bookmark, &[]).is_err());
    }

    #[test]
    fn device_paths() {
        assert_eq!(
            device_path_for(Path::new("/x/Dune.epub")),
            "KEpub/Dune.kepub.epub"
        );
        assert_eq!(
            device_path_for(Path::new("/x/Dune.kepub.epub")),
            "KEpub/Dune.kepub.epub"
        );
        assert_eq!(
            device_path_for(Path::new("/x/A: B.EPUB")),
            "KEpub/A_ B.kepub.epub"
        );
        assert_eq!(
            device_path_for(Path::new("/x/Dune.azw3")),
            "KEpub/Dune.kepub.epub"
        );
    }
}
