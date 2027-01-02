//! Small stores used by `parallax-core` workflows: duplicate groups the user
//! dismissed, app settings, reading progress, reading statistics and annotations
//! seen on devices, and calibre imports.

use std::collections::HashSet;

use parallax_epub::positions::HighlightLocation;
use parallax_types::{
    AnnotationKind, BookId, DeviceKind, DeviceSerial, ReadStatus, Timestamp, int_id, text_enum,
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::time::{now, seen_stamp};
use crate::{Library, Result};

/// A highlight, note or bookmark copied from a device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Annotation {
    /// The device's id for it (Kobo `BookmarkID`).
    pub id: String,
    pub device_serial: DeviceSerial,
    /// The make of device it was copied from.
    pub source: DeviceKind,
    pub kind: AnnotationKind,
    pub text: Option<String>,
    pub note: Option<String>,
    pub chapter: Option<String>,
    /// Reading order within the book.
    pub position: f64,
    pub created: Option<Timestamp>,
    pub modified: Option<Timestamp>,
    /// False once it's been deleted on the device.
    pub on_device: bool,
    #[serde(skip)]
    pub reader_location: Option<HighlightLocation>,
}

/// A device annotation whose range was verified against the reader's EPUB.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DeviceReaderHighlight {
    pub cfi: String,
    pub href: String,
    pub fraction: f64,
    pub text: String,
    pub note: Option<String>,
}

/// Reading progress as a device last reported it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Reading {
    pub device_serial: DeviceSerial,
    pub status: ReadStatus,
    pub percent: u8,
    pub last_read: Option<Timestamp>,
    pub time_spent_secs: Option<u64>,
    /// Where the book was open on the device (Nickel's ChapterIDBookmarked).
    #[serde(skip)]
    pub chapter: Option<String>,
    /// When the app read it from the device.
    pub seen_at: Timestamp,
}

/// Reading progress a device has just reported, to be saved; [`Reading`] once
/// the library has noted when.
#[derive(Debug, Clone, PartialEq)]
pub struct NewReading {
    pub device_serial: DeviceSerial,
    pub status: ReadStatus,
    pub percent: u8,
    pub last_read: Option<Timestamp>,
    pub time_spent_secs: Option<u64>,
    /// Where the book was open on the device.
    pub chapter: Option<String>,
}

pub(crate) fn reading_from_row(r: &rusqlite::Row) -> rusqlite::Result<Reading> {
    Ok(Reading {
        device_serial: r.get(0)?,
        status: r.get(1)?,
        percent: u8::try_from(r.get::<_, i64>(2)?.clamp(0, 100)).unwrap_or(0),
        last_read: r.get(3)?,
        time_spent_secs: r
            .get::<_, Option<i64>>(4)?
            .map(|t| u64::try_from(t).unwrap_or(0)),
        seen_at: r.get(5)?,
        chapter: r.get(6)?,
    })
}

/// Where the in-app reader was last in a book.
///
/// `cfi` is exact but only holds for this copy of the book; `href`, `fraction`
/// and `quote` find the place again if it stops resolving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ReaderPosition {
    /// An EPUB section path, or a comic's zero-based `comic-page/<index>`.
    pub href: String,
    pub cfi: String,
    /// How far through the book, from 0 to 1.
    pub fraction: f64,
    /// The start of the text on the page.
    pub quote: Option<String>,
}

/// The colour of a highlight made in the in-app reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum HighlightColor {
    Yellow,
    Green,
    Blue,
    Pink,
}

text_enum!(HighlightColor {
    Yellow = "yellow",
    Green = "green",
    Blue = "blue",
    Pink = "pink",
});

int_id! {
    /// A highlight made in the in-app reader. A book has many, so its own id
    /// goes beside this one.
    HighlightId
}

/// A highlight, with an optional note, made in the in-app reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ReaderHighlight {
    pub id: HighlightId,
    pub cfi: String,
    /// The section, as a path inside the EPUB.
    pub href: String,
    /// How far through the book, from 0 to 1, for reading order.
    pub fraction: f64,
    /// The highlighted text.
    pub text: String,
    pub note: Option<String>,
    pub color: HighlightColor,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What the reader sends to make or change a highlight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HighlightDraft {
    pub cfi: String,
    pub href: String,
    pub fraction: f64,
    pub text: String,
    pub note: Option<String>,
    pub color: HighlightColor,
}

/// A highlight's colour. One this version doesn't know is shown as yellow,
/// rather than stopping the others from listing.
pub(crate) fn color_at(r: &rusqlite::Row, column: usize) -> rusqlite::Result<HighlightColor> {
    let text: String = r.get(column)?;
    Ok(HighlightColor::parse(&text).unwrap_or(HighlightColor::Yellow))
}

/// An annotation's kind, in the same way: an unknown one is a highlight.
pub(crate) fn kind_at(r: &rusqlite::Row, column: usize) -> rusqlite::Result<AnnotationKind> {
    let text: String = r.get(column)?;
    Ok(AnnotationKind::parse(&text).unwrap_or(AnnotationKind::Highlight))
}

fn highlight_row(r: &rusqlite::Row) -> rusqlite::Result<ReaderHighlight> {
    Ok(ReaderHighlight {
        id: r.get(0)?,
        cfi: r.get(1)?,
        href: r.get(2)?,
        fraction: r.get(3)?,
        text: r.get(4)?,
        note: r.get(5)?,
        color: color_at(r, 6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

impl Library {
    /// Remembers that the group `members` (a key from `parallax-core`) in `scope`
    /// isn't a set of duplicates.
    pub fn dismiss_duplicates(&self, scope: &str, members: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO dismissed_duplicates (scope, members) VALUES (?1, ?2)",
            params![scope, members],
        )?;
        Ok(())
    }

    pub fn dismissed_duplicates(&self, scope: &str) -> Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT members FROM dismissed_duplicates WHERE scope = ?1")?;
        let keys = stmt
            .query_map([scope], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(keys)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn reader_position(&self, book_id: BookId) -> Result<Option<ReaderPosition>> {
        Ok(self
            .conn
            .query_row(
                "SELECT href, cfi, fraction, quote FROM reader_positions WHERE book_id = ?1",
                [book_id],
                |r| {
                    Ok(ReaderPosition {
                        href: r.get(0)?,
                        cfi: r.get(1)?,
                        fraction: r.get(2)?,
                        quote: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    /// When the reader's place in a book was last saved, as RFC 3339.
    pub fn reader_position_saved_at(&self, book_id: BookId) -> Result<Option<Timestamp>> {
        Ok(self
            .conn
            .query_row(
                "SELECT updated_at FROM reader_positions WHERE book_id = ?1",
                [book_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Remembers `position`. Very short books can report more than 1, so the
    /// fraction is clamped here for everything that reads it later.
    pub fn set_reader_position(&self, book_id: BookId, position: &ReaderPosition) -> Result<()> {
        self.set_reader_position_at(book_id, position, &now())
    }

    /// Remembers `position` as saved at `at`, such as a place
    /// brought over from a device, dated when it was read there.
    pub fn set_reader_position_at(
        &self,
        book_id: BookId,
        position: &ReaderPosition,
        at: &Timestamp,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO reader_positions
                 (book_id, href, cfi, fraction, quote, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                book_id,
                position.href,
                position.cfi,
                position.fraction.clamp(0.0, 1.0),
                position.quote,
                at,
            ],
        )?;
        Ok(())
    }

    /// A book's reader highlights, in reading order.
    pub fn reader_highlights(&self, book_id: BookId) -> Result<Vec<ReaderHighlight>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, cfi, href, fraction, text, note, color, created_at, updated_at
             FROM reader_highlights WHERE book_id = ?1 ORDER BY fraction, id",
        )?;
        let rows = stmt.query_map([book_id], highlight_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a highlight to `book_id`, or with `id` changes one of its own.
    /// An empty note is stored as none.
    pub fn save_reader_highlight(
        &self,
        book_id: BookId,
        id: Option<HighlightId>,
        draft: &HighlightDraft,
    ) -> Result<ReaderHighlight> {
        let note = draft.note.as_deref().filter(|n| !n.trim().is_empty());
        let fraction = draft.fraction.clamp(0.0, 1.0);
        let now = now();
        let id = if let Some(id) = id {
            let changed = self.conn.execute(
                "UPDATE reader_highlights
                     SET cfi = ?3, href = ?4, fraction = ?5, text = ?6, note = ?7,
                         color = ?8, updated_at = ?9
                     WHERE id = ?1 AND book_id = ?2",
                params![
                    id,
                    book_id,
                    draft.cfi,
                    draft.href,
                    fraction,
                    draft.text,
                    note,
                    draft.color,
                    now
                ],
            )?;
            if changed == 0 {
                return Err(crate::Error::HighlightNotFound(id));
            }
            id
        } else {
            self.conn.execute(
                "INSERT INTO reader_highlights
                         (book_id, cfi, href, fraction, text, note, color, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    book_id,
                    draft.cfi,
                    draft.href,
                    fraction,
                    draft.text,
                    note,
                    draft.color,
                    now
                ],
            )?;
            HighlightId::new(self.conn.last_insert_rowid())
        };
        Ok(self.conn.query_row(
            "SELECT id, cfi, href, fraction, text, note, color, created_at, updated_at
             FROM reader_highlights WHERE id = ?1",
            [id],
            highlight_row,
        )?)
    }

    /// Removes one of `book_id`'s highlights. Removing one already gone is fine.
    pub fn delete_reader_highlight(&self, book_id: BookId, id: HighlightId) -> Result<()> {
        self.conn.execute(
            "DELETE FROM reader_highlights WHERE id = ?1 AND book_id = ?2",
            params![id, book_id],
        )?;
        Ok(())
    }

    /// Sets, or with `None` clears, a setting.
    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                params![key, v],
            )?,
            None => self
                .conn
                .execute("DELETE FROM settings WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    /// Stores what a device says about a book's reading, as seen now, or no
    /// earlier than the copy there was sent if that's dated ahead of the clock.
    pub fn record_reading(&self, book_id: BookId, reading: &NewReading) -> Result<()> {
        let sent_at: Option<Timestamp> = self
            .conn
            .query_row(
                "SELECT sent_at FROM device_copies WHERE book_id = ?1 AND device_serial = ?2",
                params![book_id, reading.device_serial],
                |r| r.get(0),
            )
            .optional()?;
        self.conn.execute(
            "INSERT OR REPLACE INTO reading
                 (book_id, device_serial, status, percent, last_read, time_spent, seen_at, chapter)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                book_id,
                reading.device_serial,
                reading.status,
                reading.percent,
                reading.last_read,
                reading.time_spent_secs,
                seen_stamp(sent_at.as_ref()),
                reading.chapter
            ],
        )?;
        Ok(())
    }

    /// The most recently read state of a book across devices.
    pub fn reading(&self, book_id: BookId) -> Result<Option<Reading>> {
        Ok(self
            .conn
            .query_row(
                "SELECT device_serial, status, percent, last_read, time_spent, seen_at, chapter
                 FROM reading WHERE book_id = ?1
                 ORDER BY coalesce(last_read, '') DESC, seen_at DESC LIMIT 1",
                [book_id],
                reading_from_row,
            )
            .optional()?)
    }

    /// The latest place a book was open on any device, if it was ever
    /// opened: what can be put back when the book is sent again.
    pub fn saved_position(&self, book_id: BookId) -> Result<Option<Reading>> {
        Ok(self
            .conn
            .query_row(
                "SELECT device_serial, status, percent, last_read, time_spent, seen_at, chapter
                 FROM reading WHERE book_id = ?1 AND status <> 'unread'
                 ORDER BY coalesce(last_read, '') DESC, seen_at DESC LIMIT 1",
                [book_id],
                reading_from_row,
            )
            .optional()?)
    }

    /// What `device_serial` last reported about `book_id`.
    pub fn reading_on(
        &self,
        book_id: BookId,
        device_serial: &DeviceSerial,
    ) -> Result<Option<Reading>> {
        Ok(self
            .conn
            .query_row(
                "SELECT device_serial, status, percent, last_read, time_spent, seen_at, chapter
                 FROM reading WHERE book_id = ?1 AND device_serial = ?2",
                params![book_id, device_serial],
                reading_from_row,
            )
            .optional()?)
    }

    /// Replaces what `device_serial` says about `book_id`'s annotations:
    /// upserts `items` and marks the book's others there as removed from
    /// the device (they're kept). Returns how many were new or changed.
    pub fn sync_annotations(
        &mut self,
        book_id: BookId,
        device_serial: &DeviceSerial,
        items: &[Annotation],
    ) -> Result<usize> {
        type StoredAnnotation = (Option<String>, Option<String>, bool, Option<String>);
        let tx = self.conn.transaction()?;
        let mut changed = 0;
        for a in items {
            let location = a.reader_location.as_ref();
            let cfi = location.map(|l| l.cfi.as_str());
            let href = location.map(|l| l.href.as_str());
            let fraction = location.map(|l| l.fraction);
            let current: Option<StoredAnnotation> = tx
                .query_row(
                    "SELECT text, note, on_device, reader_cfi FROM annotations
                     WHERE device_serial = ?1 AND bookmark_id = ?2",
                    params![device_serial, a.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if current
                .as_ref()
                .map(|(text, note, on_device, cfi)| (text, note, *on_device, cfi.as_deref()))
                != Some((&a.text, &a.note, true, cfi))
            {
                changed += 1;
            }
            tx.execute(
                "INSERT OR REPLACE INTO annotations
                     (device_serial, bookmark_id, book_id, kind, text, note, chapter, position,
                      created, modified, on_device, reader_cfi, reader_href, reader_fraction, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11, ?12, ?13, ?14)",
                params![
                    device_serial,
                    a.id,
                    book_id,
                    a.kind,
                    a.text,
                    a.note,
                    a.chapter,
                    a.position,
                    a.created,
                    a.modified,
                    cfi,
                    href,
                    fraction,
                    a.source
                ],
            )?;
        }
        let seen: HashSet<&str> = items.iter().map(|a| a.id.as_str()).collect();
        let existing: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT bookmark_id FROM annotations
                 WHERE book_id = ?1 AND device_serial = ?2 AND on_device = 1",
            )?;
            stmt.query_map(params![book_id, device_serial], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for id in existing.iter().filter(|id| !seen.contains(id.as_str())) {
            changed += tx.execute(
                "UPDATE annotations SET on_device = 0 WHERE device_serial = ?1 AND bookmark_id = ?2",
                params![device_serial, id],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    /// A book's annotations from every device, in reading order.
    pub fn annotations(&self, book_id: BookId) -> Result<Vec<Annotation>> {
        let mut stmt = self.conn.prepare(
            "SELECT bookmark_id, device_serial, kind, text, note, chapter, position, created,
                    modified, on_device, reader_cfi, reader_href, reader_fraction, source
             FROM annotations WHERE book_id = ?1
             ORDER BY position, coalesce(created, '')",
        )?;
        let rows = stmt
            .query_map([book_id], |r| {
                Ok(Annotation {
                    id: r.get(0)?,
                    device_serial: r.get(1)?,
                    source: r.get(13)?,
                    kind: kind_at(r, 2)?,
                    text: r.get(3)?,
                    note: r.get(4)?,
                    chapter: r.get(5)?,
                    position: r.get(6)?,
                    created: r.get(7)?,
                    modified: r.get(8)?,
                    on_device: r.get(9)?,
                    reader_location: match r.get::<_, Option<String>>(10)? {
                        Some(cfi) => Some(HighlightLocation {
                            cfi,
                            href: r.get(11)?,
                            fraction: r.get(12)?,
                        }),
                        None => None,
                    },
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Active device highlights whose range was verified against the reader's
    /// EPUB. Removed annotations stay in `annotations` as a library backup.
    pub fn device_reader_highlights(&self, book_id: BookId) -> Result<Vec<DeviceReaderHighlight>> {
        let mut stmt = self.conn.prepare(
            "SELECT reader_cfi, reader_href, reader_fraction, text, note
             FROM annotations WHERE book_id = ?1 AND on_device = 1
               AND kind IN ('highlight', 'note')
               AND reader_cfi IS NOT NULL AND text IS NOT NULL
             ORDER BY reader_fraction, device_serial, bookmark_id",
        )?;
        let rows = stmt.query_map([book_id], |r| {
            Ok(DeviceReaderHighlight {
                cfi: r.get(0)?,
                href: r.get(1)?,
                fraction: r.get(2)?,
                text: r.get(3)?,
                note: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The library book imported from the calibre book with this uuid.
    pub fn calibre_link(&self, calibre_uuid: &str) -> Result<Option<BookId>> {
        Ok(self
            .conn
            .query_row(
                "SELECT book_id FROM calibre_links WHERE calibre_uuid = ?1",
                [calibre_uuid],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn record_calibre_link(&self, calibre_uuid: &str, book_id: BookId) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO calibre_links (calibre_uuid, book_id) VALUES (?1, ?2)",
            params![calibre_uuid, book_id],
        )?;
        Ok(())
    }

    /// Stores the latest reading statistics for a device (any JSON value).
    pub fn save_reading_stats(&self, device_serial: &DeviceSerial, stats: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO reading_stats (device_serial, taken_at, stats)
             VALUES (?1, ?2, ?3)",
            params![device_serial, now(), stats],
        )?;
        Ok(())
    }

    /// The most recently saved reading statistics: (device serial, when, JSON).
    pub fn latest_reading_stats(&self) -> Result<Option<(DeviceSerial, Timestamp, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT device_serial, taken_at, stats FROM reading_stats
                 ORDER BY taken_at DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query_count::tests::with_books;

    #[test]
    fn an_unknown_colour_or_kind_doesnt_stop_the_rest_from_listing() {
        let (_dir, lib) = with_books(1);
        lib.conn
            .execute_batch(
                "INSERT INTO reader_highlights
                     (book_id, cfi, href, fraction, text, color, created_at, updated_at)
                 VALUES (1, 'c', 'c1.xhtml', 0.1, 'Mine.', 'orange', '', '');
                 INSERT INTO annotations (book_id, device_serial, bookmark_id, kind, text, position)
                 VALUES (1, 's', 'a', 'underline', 'Theirs.', 1);",
            )
            .unwrap();
        let made = lib.reader_highlights(BookId::new(1)).unwrap();
        assert_eq!(made[0].color, HighlightColor::Yellow);
        let copied = lib.annotations(BookId::new(1)).unwrap();
        assert_eq!(copied[0].kind, AnnotationKind::Highlight);
        assert_eq!(lib.highlights().unwrap().len(), 2);
    }
}
