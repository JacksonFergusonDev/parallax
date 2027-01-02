//! Which books are on which devices, as far as the library knows. Copies made
//! from the library are recorded in `source`.

use std::collections::HashSet;

use parallax_types::{BookId, ContentId, DevicePath, DeviceSerial, Timestamp};
use rusqlite::params;
use serde::Serialize;

use crate::time::{modified_at, predate_reports, sent_stamp, write_transaction};
use crate::{Library, Result};

/// Where a book has been sent.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceCopy {
    pub book_id: BookId,
    pub device_serial: DeviceSerial,
    pub device_path: DevicePath,
    pub content_id: ContentId,
    pub sent_at: Timestamp,
    pub comic_profile: Option<String>,
    /// Going back to a snapshot left the book unlike this copy.
    pub outdated: bool,
}

impl DeviceCopy {
    /// Whether the copy lacks the book as it is, changed at `modified_at`.
    pub fn is_behind(&self, modified_at: &Timestamp) -> bool {
        self.outdated || *modified_at > self.sent_at
    }
}

impl Library {
    /// Links a book to a copy already on a device, as of now. For a copy made
    /// from the library, see [`Library::record_sent`].
    pub fn record_device_copy(
        &self,
        book_id: BookId,
        device_serial: &DeviceSerial,
        device_path: &DevicePath,
        content_id: &ContentId,
    ) -> Result<()> {
        let tx = write_transaction(&self.conn)?;
        let sent_at = sent_stamp(modified_at(&self.conn, book_id)?.as_ref());
        self.conn.execute(
            "INSERT OR REPLACE INTO device_copies
                 (book_id, device_serial, device_path, content_id, sent_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![book_id, device_serial, device_path, content_id, sent_at],
        )?;
        predate_reports(&self.conn, book_id, device_serial, &sent_at)?;
        tx.commit()?;
        Ok(())
    }

    pub fn device_copies(&self, device_serial: &DeviceSerial) -> Result<Vec<DeviceCopy>> {
        let mut stmt = self.conn.prepare(
            "SELECT book_id, device_serial, device_path, content_id, sent_at, comic_profile, outdated FROM device_copies WHERE device_serial = ?1",
        )?;
        let copies = stmt
            .query_map([device_serial], |r| {
                Ok(DeviceCopy {
                    book_id: r.get(0)?,
                    device_serial: r.get(1)?,
                    device_path: r.get(2)?,
                    content_id: r.get(3)?,
                    sent_at: r.get(4)?,
                    comic_profile: r.get(5)?,
                    outdated: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(copies)
    }

    /// Ids of books with a copy on any device.
    pub fn books_on_any_device(&self) -> Result<HashSet<BookId>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT book_id FROM device_copies")?;
        let ids = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Forgets that a book is on a device (after removing it there).
    pub fn remove_device_copy(&self, book_id: BookId, device_serial: &DeviceSerial) -> Result<()> {
        self.conn.execute(
            "DELETE FROM device_copies WHERE book_id = ?1 AND device_serial = ?2",
            params![book_id, device_serial],
        )?;
        Ok(())
    }
}
