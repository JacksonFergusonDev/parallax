//! What the library knows from devices about each book: the copies on them,
//! what they last said about reading it, and your place in it. Going back to a
//! snapshot doesn't change any device, so it keeps all this as it is now.

use rusqlite::{Params, Row, params};
use serde::{Deserialize, Serialize};

use parallax_types::BookId;

use crate::{Library, Result};

/// One book's device state. A removed book's is held with its files, as its
/// rows go with it.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct DeviceState {
    /// The book's `modified_at`, which the copies were up to date with or not.
    modified_at: String,
    copies: Vec<Copy>,
    reading: Vec<Reading>,
    place: Option<Place>,
}

/// A row of `device_copies`.
#[derive(Debug, Serialize, Deserialize)]
struct Copy {
    device_serial: String,
    device_path: String,
    content_id: String,
    sent_at: String,
    comic_profile: Option<String>,
    outdated: bool,
}

/// A row of `reading`.
#[derive(Debug, Serialize, Deserialize)]
struct Reading {
    device_serial: String,
    status: String,
    percent: i64,
    last_read: Option<String>,
    time_spent: Option<i64>,
    seen_at: String,
    chapter: Option<String>,
}

/// A row of `reader_positions`.
#[derive(Debug, Serialize, Deserialize)]
struct Place {
    href: String,
    cfi: String,
    fraction: f64,
    quote: Option<String>,
    updated_at: String,
}

impl Library {
    pub(crate) fn device_state(&self, id: BookId) -> Result<DeviceState> {
        let modified_at =
            self.conn
                .query_row("SELECT modified_at FROM books WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
        let copies = self.rows(
            "SELECT device_serial, device_path, content_id, sent_at, comic_profile, outdated
             FROM device_copies WHERE book_id = ?1",
            [id],
            |r| {
                Ok(Copy {
                    device_serial: r.get(0)?,
                    device_path: r.get(1)?,
                    content_id: r.get(2)?,
                    sent_at: r.get(3)?,
                    comic_profile: r.get(4)?,
                    outdated: r.get(5)?,
                })
            },
        )?;
        let reading = self.rows(
            "SELECT device_serial, status, percent, last_read, time_spent, seen_at, chapter
             FROM reading WHERE book_id = ?1",
            [id],
            |r| {
                Ok(Reading {
                    device_serial: r.get(0)?,
                    status: r.get(1)?,
                    percent: r.get(2)?,
                    last_read: r.get(3)?,
                    time_spent: r.get(4)?,
                    seen_at: r.get(5)?,
                    chapter: r.get(6)?,
                })
            },
        )?;
        let place = self
            .rows(
                "SELECT href, cfi, fraction, quote, updated_at
                 FROM reader_positions WHERE book_id = ?1",
                [id],
                |r| {
                    Ok(Place {
                        href: r.get(0)?,
                        cfi: r.get(1)?,
                        fraction: r.get(2)?,
                        quote: r.get(3)?,
                        updated_at: r.get(4)?,
                    })
                },
            )?
            .pop();
        Ok(DeviceState {
            modified_at,
            copies,
            reading,
            place,
        })
    }

    /// The rows that can be read. One that can't is no use to anything, and
    /// mustn't stop its book being removed.
    fn rows<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnMut(&Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt
            .query_map(params, read)?
            .filter_map(rusqlite::Result::ok);
        Ok(rows.collect())
    }

    /// Puts `state` in place of what a restored snapshot has for book `id`.
    ///
    /// A copy is out of date if going back changed the book, unless the
    /// snapshot has the same send: then it's as out of date as it was there.
    /// Custom covers aren't kept with snapshots, so that can't be told for a
    /// changed book that has one.
    pub(crate) fn put_device_state(&self, id: BookId, state: &DeviceState) -> Result<()> {
        let (modified_at, custom_cover): (String, bool) = self.conn.query_row(
            "SELECT modified_at, custom_cover FROM books WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let changed = modified_at != state.modified_at;
        let then: Vec<(String, String, bool)> = self.rows(
            "SELECT device_serial, sent_at, outdated FROM device_copies WHERE book_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        for table in ["device_copies", "reading", "reader_positions"] {
            self.conn
                .execute(&format!("DELETE FROM {table} WHERE book_id = ?1"), [id])?;
        }
        for copy in &state.copies {
            let same_send = then
                .iter()
                .find(|(serial, sent_at, _)| {
                    *serial == copy.device_serial && *sent_at == copy.sent_at
                })
                .filter(|_| !(changed && custom_cover));
            let outdated = same_send.map_or(copy.outdated || changed, |&(.., outdated)| outdated);
            self.conn.execute(
                "INSERT INTO device_copies
                     (book_id, device_serial, device_path, content_id, sent_at,
                      comic_profile, outdated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    copy.device_serial,
                    copy.device_path,
                    copy.content_id,
                    copy.sent_at,
                    copy.comic_profile,
                    outdated
                ],
            )?;
        }
        for reading in &state.reading {
            self.conn.execute(
                "INSERT INTO reading
                     (book_id, device_serial, status, percent, last_read, time_spent,
                      seen_at, chapter)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    reading.device_serial,
                    reading.status,
                    reading.percent,
                    reading.last_read,
                    reading.time_spent,
                    reading.seen_at,
                    reading.chapter
                ],
            )?;
        }
        if let Some(place) = &state.place {
            self.conn.execute(
                "INSERT INTO reader_positions
                     (book_id, href, cfi, fraction, quote, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    place.href,
                    place.cfi,
                    place.fraction,
                    place.quote,
                    place.updated_at
                ],
            )?;
        }
        Ok(())
    }
}
