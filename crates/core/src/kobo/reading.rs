//! Reading progress and places, kept the same on a Kobo and in the library.
//!
//! The order matters: [`restore_positions`], then [`sync_reading`], then
//! [`sync_reader_places`]. [`reconcile`](crate::kobo::connect::reconcile) runs
//! them that way.

use std::collections::HashMap;
use std::path::Path;

use parallax_device::{DeviceBook, ReadStatus};
use parallax_device_kobo::{KoboDevice, Position, Resets, set_read_status};
use parallax_library::{Format, Library, LibraryHandle, NewReading};
use parallax_types::{ContentId, DeviceSerial, Timestamp};
use serde::Serialize;

/// Copies the reading progress Nickel shows for library books on `device`
/// into the library, so it's visible with the Kobo unplugged. Only reads the
/// device. Returns how many books were updated.
pub fn sync_reading(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_device_kobo::Result<usize> {
    let serial = device.version().serial.clone();
    let has_copies = library
        .with(|library| library.device_copies(&serial))
        .is_ok_and(|copies| !copies.is_empty());
    if !has_copies {
        return Ok(0);
    }
    let db = device.open_db()?;
    let chapters = db.bookmarked_chapters()?;
    let books = db.books()?;
    drop(db);
    Ok(library.with(|library| record_progress(library, &serial, books, &chapters)))
}

/// Saves what a Kobo says about each book the library has a copy of there now,
/// all in one step so none goes in between.
fn record_progress(
    library: &Library,
    serial: &DeviceSerial,
    books: Vec<DeviceBook>,
    chapters: &HashMap<ContentId, String>,
) -> usize {
    let copies = library.device_copies(serial).unwrap_or_default();
    let mut n = 0;
    for book in books {
        let Some(copy) = copies.iter().find(|c| c.content_id == book.id) else {
            continue;
        };
        let chapter = chapters.get(&book.id).map(String::as_str);
        let last_read = book.last_read.map(Timestamp::rfc3339);
        // The same report again is saved if the copy has been sent since, so
        // that it counts as coming after that send (see `seen_since`).
        let unchanged = library
            .reading(copy.book_id)
            .ok()
            .flatten()
            .is_some_and(|r| {
                r.device_serial == *serial
                    && seen_since(&r.seen_at, &copy.sent_at)
                    && r.status == book.read_status
                    && r.percent == book.percent_read
                    && r.last_read == last_read
                    && r.time_spent_secs == book.reading_time_secs
                    && r.chapter.as_deref() == chapter
            });
        if !unchanged
            && library
                .record_reading(
                    copy.book_id,
                    &NewReading {
                        device_serial: serial.clone(),
                        status: book.read_status,
                        percent: book.percent_read,
                        last_read: last_read.clone(),
                        time_spent_secs: book.reading_time_secs,
                        chapter: chapter.map(str::to_owned),
                    },
                )
                .is_ok()
        {
            n += 1;
        }
    }
    n
}

/// Puts back where library books were open, in copies sent since a device
/// last reported them and that Nickel shows as never opened: a book removed
/// and sent again, sent to another Kobo, or a comic sent again as a newly
/// prepared copy. The place is the latest any device reported. Run it before
/// [`sync_reading`], which would record the fresh copy as unread. Returns
/// how many books were restored.
pub fn restore_positions(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
) -> parallax_device_kobo::Result<usize> {
    let serial = device.version().serial.clone();
    let has_copies = library
        .with(|library| library.device_copies(&serial))
        .is_ok_and(|copies| !copies.is_empty());
    if !has_copies {
        return Ok(0);
    }
    let unopened: Vec<ContentId> = device
        .open_db()?
        .books()?
        .into_iter()
        .filter(|b| b.read_status == ReadStatus::Unread && b.percent_read == 0)
        .map(|b| b.id)
        .collect();
    let pending = library.with(|library| places_to_restore(library, &serial, &unopened));
    if pending.is_empty() {
        return Ok(0);
    }
    let mut writer = device.open_writer(backup_root)?;
    let restored = parallax_device_kobo::restore_positions(&mut writer, &pending);
    writer.close()?;
    Ok(restored?.len())
}

/// The latest place any device reported in each `unopened` book sent to this
/// Kobo since it last reported one.
fn places_to_restore(
    library: &Library,
    serial: &DeviceSerial,
    unopened: &[ContentId],
) -> Vec<(ContentId, Position)> {
    let copies = library.device_copies(serial).unwrap_or_default();
    let mut pending = Vec::new();
    for copy in copies.iter().filter(|c| unopened.contains(&c.content_id)) {
        // Reported by this device since it was sent: what it shows is current.
        let reported = library
            .reading_on(copy.book_id, serial)
            .ok()
            .flatten()
            .is_some_and(|r| seen_since(&r.seen_at, &copy.sent_at));
        if reported {
            continue;
        }
        let Some(saved) = library.saved_position(copy.book_id).ok().flatten() else {
            continue;
        };
        pending.push((
            copy.content_id.clone(),
            Position {
                chapter: saved.chapter,
                status: saved.status,
                percent: saved.percent,
                last_read: saved
                    .last_read
                    .as_ref()
                    .and_then(Timestamp::moment)
                    .map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
                time_spent_secs: saved.time_spent_secs,
            },
        ));
    }
    pending
}

/// Whether a report at `seen_at` came after a copy sent at `sent_at`. Reports are
/// timed to the second and copies to the millisecond, or to the second if an
/// older version sent them. A time to the second counts as the end of it (see
/// [`Timestamp`]), so a report in the same second counts as a later one, as when
/// both were to the second. A report about a copy dated ahead of the clock is
/// dated no earlier than the copy (see `Library::record_reading`).
fn seen_since(seen_at: &Timestamp, sent_at: &Timestamp) -> bool {
    seen_at >= sent_at
}

/// What [`sync_reader_places`] moved, by direction.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PlacesSynced {
    /// Books whose desktop reader place now follows the Kobo.
    pub to_reader: usize,
    /// Books whose Kobo place now follows the desktop reader.
    pub to_kobo: usize,
}

/// Seconds the newer side must lead by. Both clocks are to the second, and
/// the Kobo's may drift a little from the computer's.
const PLACE_SLACK_SECS: i64 = 60;

/// Keeps your place the same on a Kobo and in the desktop reader: for each
/// library EPUB on the Kobo, whichever was read last wins. The Kobo's place
/// (a chapter start, a `koboSpan`, or an Adobe point) is located in
/// the exact book on the Kobo and mapped to a CFI in the library EPUB. A
/// desktop place is matched to a KEPUB span by the text it starts with.
/// Run it after [`sync_reading`].
pub fn sync_reader_places(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
) -> parallax_device_kobo::Result<PlacesSynced> {
    use parallax_epub::positions::{
        ReaderAnchor, kobo_place_for_quote, reader_anchor_for_kobo_bookmark,
    };

    let serial = device.version().serial.clone();
    // Held so that no book here goes, or gives its id to another, before its
    // place is saved.
    let (copies, _hold) = library.with(|library| {
        let copies = library.device_copies(&serial).unwrap_or_default();
        let ids = copies.iter().map(|copy| copy.book_id).collect();
        (copies, library.hold_files(ids))
    });
    if copies.is_empty() {
        return Ok(PlacesSynced::default());
    }
    let db = device.open_db()?;
    let chapters = db.bookmarked_chapters()?;
    let kobo_books = db.books()?;
    drop(db);
    let mut synced = PlacesSynced::default();
    let mut to_kobo = Vec::new();
    for copy in &copies {
        let Ok((book, library_file, reader, saved_at)) = library.with(|library| {
            let id = copy.book_id;
            Ok::<_, parallax_library::Error>((
                library.book(id)?,
                library.book_file(id),
                library.reader_position(id).ok().flatten(),
                library.reader_position_saved_at(id).ok().flatten(),
            ))
        }) else {
            continue;
        };
        let device_book = device.mount().join(&copy.device_path);
        if book.format != Format::Epub || !device_book.is_file() {
            continue;
        }
        let Some(on_kobo) = kobo_books.iter().find(|b| b.id == copy.content_id) else {
            continue;
        };
        let reader_at = saved_at.as_ref().and_then(Timestamp::moment);
        let kobo_at = on_kobo.last_read;
        let kobo_place = chapters.get(&copy.content_id);
        let newer = |a: Option<chrono::DateTime<chrono::Utc>>,
                     b: Option<chrono::DateTime<chrono::Utc>>| match (a, b) {
            (Some(a), Some(b)) => (a - b).num_seconds() > PLACE_SLACK_SECS,
            (Some(_), None) => true,
            _ => false,
        };
        if newer(kobo_at, reader_at)
            && on_kobo.read_status == ReadStatus::Reading
            && let Some(bookmark) = kobo_place
        {
            let Ok(Some(ReaderAnchor { href, cfi, quote })) =
                reader_anchor_for_kobo_bookmark(&device_book, &library_file, bookmark)
            else {
                continue;
            };
            let at = Timestamp::secs(kobo_at.unwrap_or_else(chrono::Utc::now));
            let position = parallax_library::ReaderPosition {
                href,
                cfi,
                fraction: f64::from(on_kobo.percent_read) / 100.0,
                quote,
            };
            // A page turned in the reader since then is newer still.
            let moved = library.with(|library| {
                library
                    .reader_position_saved_at(copy.book_id)
                    .is_ok_and(|now| now == saved_at)
                    && library
                        .set_reader_position_at(copy.book_id, &position, &at)
                        .is_ok()
            });
            if moved {
                synced.to_reader += 1;
            }
        } else if newer(reader_at, kobo_at)
            && let Some(reader) = reader
            && let Some(quote) = reader.quote.as_deref()
            && let Some(place) = kobo_place_for_quote(&device_book, &reader.href, quote)
                .ok()
                .flatten()
            && kobo_place.map(|p| p.split_once(':').map_or(p.as_str(), |(base, _)| base))
                != Some(place.as_str())
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let percent = (reader.fraction.clamp(0.0, 1.0) * 100.0).round() as u8;
            to_kobo.push((
                copy.content_id.clone(),
                Position {
                    chapter: Some(place),
                    status: ReadStatus::Reading,
                    percent: percent.max(1),
                    last_read: reader_at.map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
                    time_spent_secs: on_kobo.reading_time_secs,
                },
            ));
        }
    }
    if !to_kobo.is_empty() {
        let mut writer = device.open_writer(backup_root)?;
        let moved = parallax_device_kobo::move_positions(&mut writer, &to_kobo);
        writer.close()?;
        synced.to_kobo = moved?.len();
    }
    Ok(synced)
}

/// Changes reading status in one backed-up write session, then refreshes the
/// library's copy of the progress.
pub fn change_reading_status(
    library: Option<&mut impl LibraryHandle>,
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[ContentId],
    status: ReadStatus,
    resets: Resets,
) -> parallax_device_kobo::Result<usize> {
    let mut writer = device.open_writer(backup_root)?;
    let changed = set_read_status(&mut writer, content_ids, status, resets);
    writer.close()?;
    if let Some(library) = library {
        sync_reading(library, device)?;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::seen_since;

    #[test]
    fn a_report_in_the_second_a_copy_was_sent_counts_as_later() {
        for sent in ["2026-11-01T10:00:05Z", "2026-11-01T10:00:05.123Z"] {
            let since = |seen: &str| seen_since(&seen.into(), &sent.into());
            assert!(!since("2026-11-01T10:00:04Z"), "{sent}");
            assert!(since("2026-11-01T10:00:05Z"), "{sent}");
            assert!(since("2026-11-01T10:00:06Z"), "{sent}");
        }
    }

    #[test]
    fn times_that_arent_parallaxs_are_compared_as_written() {
        let sent = "2026-11-01T10:00:05.123Z";
        for (seen, at, since) in [
            ("", "", true),
            ("", sent, false),
            (sent, "", true),
            ("2026-11-01 10:00:09", sent, false),
            ("2026-11-01T10:00:09.000", sent, true),
            ("2026-11-01T12:00:00+02:00", sent, true),
            ("yesterday", sent, true),
            (sent, "yesterday", false),
        ] {
            assert_eq!(
                seen_since(&seen.into(), &at.into()),
                since,
                "{seen:?} {at:?}"
            );
        }
    }
}
