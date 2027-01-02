//! Taking books out of the library, without their ids going to others.

use std::fs;

use crate::error::io_err;
use crate::snapshots::RemovedNote;
use crate::{Error, Library, Result};
use parallax_types::BookId;

/// Where the settings table keeps the highest id any book has had, so that a
/// removed book's id is never given to another, as `SQLite` would: devices keep
/// the ids of what was sent to them, and work carries ids from step to step.
/// It's with the settings because going back to a snapshot keeps them. It isn't
/// one of them: it's in no list of settings, so nothing shows, exports or resets
/// it. Versions that don't know it leave it alone, but can still reuse an id.
pub(crate) const HIGHEST_ID: &str = "highest_book_id";

impl Library {
    /// Removes a book. Its files are held for
    /// [`REMOVED_KEPT_DAYS`](crate::REMOVED_KEPT_DAYS), so going back to a
    /// snapshot from before this brings it back.
    pub fn remove(&mut self, id: BookId) -> Result<()> {
        let book = self.book(id)?;
        if self.holds.any(Some(&[id])) {
            return Err(Error::InUse(book.title));
        }
        let note = RemovedNote {
            hash: self
                .conn
                .query_row("SELECT file_hash FROM books WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?,
            title: book.title,
            device: Some(self.device_state(id)?),
        };
        let transaction = self.conn.unchecked_transaction()?;
        self.note_highest_id()?;
        transaction.execute("DELETE FROM books WHERE id = ?1", [id])?;
        let held = self.hold_book_dir(id, Some(&note))?;
        if let Err(error) = transaction.commit() {
            if let Some(held) = held {
                let dir = self.book_dir(id);
                fs::rename(held, &dir).map_err(|e| io_err(&dir, e))?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    /// Notes the highest id any book has had, for [`HIGHEST_ID`]. Call before
    /// books leave the library.
    pub(crate) fn note_highest_id(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value)
             SELECT ?1, CAST(MAX(
                 COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1), 0),
                 COALESCE((SELECT MAX(id) FROM books), 0)) AS TEXT)",
            [HIGHEST_ID],
        )?;
        Ok(())
    }
}
