//! Going back to how the library was before a big change.
//!
//! A snapshot is a copy of `library.sqlite` taken before a removal or bulk
//! change, in `snapshots/`. Books' files live outside the database, so removed
//! books' folders are held in `removed/` rather than deleted. Going back
//! matches the folders in `books/` to the snapshot's rows: books the snapshot
//! has are brought back from `removed/`, and books it doesn't have (added
//! since) are moved there. Settings stay as they are now; they aren't part of
//! what a change did. So does what's known from devices (see
//! `device_state`), which going back doesn't change.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Duration, Utc};
use parallax_types::{BookId, FileHash, Recorded, Timestamp, text_enum};
use rusqlite::backup::{Backup, Progress};
use rusqlite::{Connection, MAIN_DB, OpenFlags, params};
use serde::{Deserialize, Serialize};

use crate::device_state::DeviceState;
use crate::error::io_err;
use crate::files::book_dir;
use crate::{Error, Library, Result, schema};

/// Snapshots kept; older ones are deleted.
pub const SNAPSHOTS_KEPT: usize = 30;
/// How long removed books' files are held.
pub const REMOVED_KEPT_DAYS: i64 = 30;

const SNAPSHOT_DIR: &str = "snapshots";
const REMOVED_DIR: &str = "removed";
const REMOVED_NOTE: &str = "removed.json";
const PREFIX: &str = "library-";
const EXTENSION: &str = ".sqlite";
const STAMP: &str = "%Y%m%d-%H%M%S%.3f";

/// A change a snapshot is taken before. Snapshots hold these names, so they never
/// change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub enum SnapshotOp {
    #[serde(rename = "remove")]
    Remove,
    #[serde(rename = "restore")]
    Restore,
    #[serde(rename = "kindle-import")]
    KindleImport,
    #[serde(rename = "tidy")]
    Tidy,
    #[serde(rename = "calibre")]
    Calibre,
    #[serde(rename = "kobo-import")]
    KoboImport,
    #[serde(rename = "repair")]
    Repair,
    #[serde(rename = "tune_up")]
    TuneUp,
    #[serde(rename = "enhance")]
    Enhance,
}

text_enum!(SnapshotOp {
    Remove = "remove",
    Restore = "restore",
    KindleImport = "kindle-import",
    Tidy = "tidy",
    Calibre = "calibre",
    KoboImport = "kobo-import",
    Repair = "repair",
    TuneUp = "tune_up",
    Enhance = "enhance",
});

/// A point the library can go back to, newest first in [`snapshots`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Snapshot {
    #[serde(default)]
    pub file: String,
    pub at: Timestamp,
    /// The change this was taken before, which another version may have made.
    pub op: Recorded<SnapshotOp>,
    /// What it changed, in words: a title, or "3 books".
    pub detail: Option<String>,
    /// Books in the library at the time.
    pub books: i64,
    /// Why this snapshot can't be used; `None` when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

/// A [`Snapshot`] as it's written beside the database copy.
#[derive(Serialize)]
struct SnapshotNote<'a> {
    /// Always empty: the notes have had the key since the first, and a
    /// listing takes the name from the file itself.
    file: &'static str,
    at: Timestamp,
    op: Recorded<SnapshotOp>,
    detail: Option<&'a str>,
    books: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SnapshotRestore {
    /// The snapshot of how the library was just before going back.
    pub safety_snapshot: String,
    /// Books brought back from `removed/`.
    pub restored: usize,
    /// Books added since the snapshot, moved to `removed/`.
    pub set_aside: usize,
    /// Books in the snapshot whose files are gone for good.
    pub lost: Vec<String>,
}

/// The book a folder in `removed/` held.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct RemovedNote {
    pub(crate) hash: FileHash,
    pub(crate) title: String,
    /// `None` in notes from older versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<DeviceState>,
}

impl Library {
    fn snapshot_dir(&self) -> PathBuf {
        self.root.join(SNAPSHOT_DIR)
    }

    /// Saves the database before a change. `op` and `detail` describe the
    /// change; see [`Snapshot`].
    pub fn snapshot(&self, op: SnapshotOp, detail: Option<&str>) -> Result<PathBuf> {
        let dir = self.snapshot_dir();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        let path = loop {
            let name = format!("{PREFIX}{}{EXTENSION}", Utc::now().format(STAMP));
            let path = dir.join(name);
            if !path.exists() {
                break path;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        {
            let mut dest = Connection::open(&path)?;
            let backup = Backup::new(&self.conn, &mut dest)?;
            backup.run_to_completion(256, std::time::Duration::ZERO, None)?;
        }
        let note = SnapshotNote {
            file: "",
            at: Timestamp::millis(Utc::now()),
            op: op.into(),
            detail,
            books: self
                .conn
                .query_row("SELECT count(*) FROM books", [], |r| r.get(0))?,
        };
        let sidecar = path.with_extension("json");
        let json = serde_json::to_vec_pretty(&note).map_err(|e| io_err(&sidecar, e.into()))?;
        fs::write(&sidecar, json).map_err(|e| io_err(&sidecar, e))?;
        self.prune_snapshots();
        Ok(path)
    }

    /// This library's [`snapshots`].
    pub fn snapshots(&self) -> Vec<Snapshot> {
        snapshots(&self.root)
    }

    /// Takes the library back to `file`, a name from [`Library::snapshots`].
    /// The library as it is now is saved as a snapshot first, so this can be
    /// undone too.
    pub fn restore_snapshot(&mut self, file: &str) -> Result<SnapshotRestore> {
        let path = self.snapshot_dir().join(file);
        if !is_snapshot(file) || !path.is_file() {
            return Err(Error::CannotRestore("there's no such snapshot".to_owned()));
        }
        if let Some(why) = restore_blocker(&path) {
            return Err(Error::CannotRestore(why));
        }
        if self.holds.any(None) {
            return Err(Error::CannotRestore(
                "books are being read or sent; try again once that's done".to_owned(),
            ));
        }

        self.note_highest_id()?;
        let before = self.book_notes()?;
        let settings = self.all_settings()?;
        let safety = self.snapshot(SnapshotOp::Restore, Some(file))?;

        // Restoring replaces rows without firing the duplicate index's
        // triggers. Forgotten first, in case a later step fails.
        self.similar.take();
        self.conn.restore(MAIN_DB, &path, None::<fn(Progress)>)?;
        schema::migrate(&self.conn)?;
        self.conn.execute("DELETE FROM settings", [])?;
        for (key, value) in settings {
            self.conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                params![key, value],
            )?;
        }
        self.keep_device_state(&before)?;
        // The snapshot's own books too: some may turn out to be lost.
        self.note_highest_id()?;

        let mut outcome = self.match_files_to_rows(&before)?;
        outcome.safety_snapshot = safety
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(outcome)
    }

    /// Gives the restored books the device state they had just before going
    /// back, or were removed with. Books are matched by hash, as ids may
    /// differ.
    fn keep_device_state(&self, before: &HashMap<BookId, RemovedNote>) -> Result<()> {
        let held = self.held_books();
        let mut states: HashMap<&FileHash, &DeviceState> = held
            .iter()
            .filter_map(|(hash, (_, note))| Some((hash, note.device.as_ref()?)))
            .collect();
        states.extend(
            before
                .values()
                .filter_map(|note| Some((&note.hash, note.device.as_ref()?))),
        );
        let books: Vec<(BookId, FileHash)> = {
            let mut stmt = self.conn.prepare("SELECT id, file_hash FROM books")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let tx = self.conn.unchecked_transaction()?;
        for (id, hash) in books {
            if let Some(state) = states.get(&hash) {
                self.put_device_state(id, state)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Makes `books/` agree with the database after going back.
    fn match_files_to_rows(
        &self,
        before: &HashMap<BookId, RemovedNote>,
    ) -> Result<SnapshotRestore> {
        let mut outcome = SnapshotRestore::default();
        let rows: HashMap<BookId, (FileHash, String, u64)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, file_hash, title, file_size FROM books")?;
            stmt.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
                .collect::<rusqlite::Result<_>>()?
        };

        // Older versions reused ids, so a folder belongs to a row only if it
        // held the same book before going back: the same hash. Files can't be
        // hashed to tell, as a converted book's hash is of the file it was
        // made from. A folder no row described has only its size to go by.
        let books = self.root.join("books");
        for entry in fs::read_dir(&books)
            .map_err(|e| io_err(&books, e))?
            .flatten()
        {
            let Some(id) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            let row = rows.get(&id);
            let note = before.get(&id);
            let same_book = row
                .zip(note)
                .is_none_or(|((hash, ..), note)| *hash == note.hash);
            let size = fs::metadata(crate::format::stored_file(&entry.path())).map(|m| m.len());
            if same_book && row.is_some_and(|r| size.as_ref().ok() == Some(&r.2)) {
                continue;
            }
            self.hold_book_dir(id, note)?;
            if row.is_none() || !same_book {
                outcome.set_aside += 1;
            }
        }

        let held = self.held_books();
        for (id, (hash, title, _)) in &rows {
            let dir = book_dir(&self.root, *id);
            if crate::format::has_stored_file(&dir) {
                continue;
            }
            if let Some((from, _)) = held.get(hash) {
                fs::rename(from, &dir).map_err(|e| io_err(&dir, e))?;
                let _ = fs::remove_file(dir.join(REMOVED_NOTE));
                outcome.restored += 1;
            } else {
                self.conn.execute("DELETE FROM books WHERE id = ?1", [id])?;
                outcome.lost.push(title.clone());
            }
        }

        // Custom covers aren't versioned: a row can't claim one that's gone.
        let custom: Vec<BookId> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM books WHERE custom_cover = 1")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for id in custom {
            if !self.custom_cover_file(id).is_file() {
                self.conn
                    .execute("UPDATE books SET custom_cover = 0 WHERE id = ?1", [id])?;
                // The copies may have it.
                self.conn.execute(
                    "UPDATE device_copies SET outdated = 1 WHERE book_id = ?1",
                    [id],
                )?;
            }
        }
        outcome.lost.sort();
        Ok(outcome)
    }

    /// Moves a book's folder to `removed/`. A book with no folder has nothing
    /// to hold. `book` is the book it held, if known.
    pub(crate) fn hold_book_dir(
        &self,
        id: BookId,
        book: Option<&RemovedNote>,
    ) -> Result<Option<PathBuf>> {
        let dir = book_dir(&self.root, id);
        if !dir.exists() {
            return Ok(None);
        }
        let removed = self.root.join(REMOVED_DIR);
        fs::create_dir_all(&removed).map_err(|e| io_err(&removed, e))?;
        let dest = loop {
            let dest = removed.join(format!("{}-{id}", Utc::now().format(STAMP)));
            if !dest.exists() {
                break dest;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        // Empty for a book that isn't known, which no book's row matches.
        let unknown = RemovedNote::default();
        let note = book.unwrap_or(&unknown);
        let path = dir.join(REMOVED_NOTE);
        let json = serde_json::to_vec_pretty(note).map_err(|e| io_err(&path, e.into()))?;
        fs::write(&path, json).map_err(|e| io_err(&path, e))?;
        if let Err(error) = fs::rename(&dir, &dest) {
            let _ = fs::remove_file(path);
            return Err(io_err(&dest, error));
        }
        Ok(Some(dest))
    }

    /// Held folders by file hash, the newest where a book was removed twice.
    fn held_books(&self) -> HashMap<FileHash, (PathBuf, RemovedNote)> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(self.root.join(REMOVED_DIR))
            .map_or_default(|d| d.flatten().map(|e| e.path()).collect());
        dirs.sort();
        dirs.into_iter()
            .filter_map(|dir| {
                let bytes = fs::read(dir.join(REMOVED_NOTE)).ok()?;
                let note: RemovedNote = serde_json::from_slice(&bytes).ok()?;
                Some((note.hash.clone(), (dir, note)))
            })
            .collect()
    }

    fn book_notes(&self) -> Result<HashMap<BookId, RemovedNote>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, file_hash, title FROM books")?;
        let mut notes: HashMap<BookId, RemovedNote> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    RemovedNote {
                        hash: r.get(1)?,
                        title: r.get(2)?,
                        device: None,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (&id, note) in &mut notes {
            note.device = Some(self.device_state(id)?);
        }
        Ok(notes)
    }

    fn all_settings(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let settings = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(settings)
    }

    /// Best effort: failing to tidy old copies never fails a change.
    fn prune_snapshots(&self) {
        let dir = self.snapshot_dir();
        let names = snapshot_names(&dir);
        let excess = names.len().saturating_sub(SNAPSHOTS_KEPT);
        for name in &names[..excess] {
            let path = dir.join(name);
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("json"));
        }
        let cutoff = (Utc::now() - Duration::days(REMOVED_KEPT_DAYS))
            .format(STAMP)
            .to_string();
        let Ok(held) = fs::read_dir(self.root.join(REMOVED_DIR)) else {
            return;
        };
        for entry in held.flatten() {
            if entry.file_name().to_string_lossy().as_ref() < cutoff.as_str() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// The snapshots of the library at `root`, newest first. Each is checked, which
/// takes a while, so this doesn't need the library itself.
pub fn snapshots(root: &Path) -> Vec<Snapshot> {
    let dir = root.join(SNAPSHOT_DIR);
    let mut names = snapshot_names(&dir);
    names.reverse();
    names
        .into_iter()
        .filter_map(|file| {
            let path = dir.join(&file);
            // Written last, so a snapshot being taken isn't listed yet.
            let bytes = fs::read(path.with_extension("json")).ok()?;
            let mut note: Snapshot = serde_json::from_slice(&bytes).ok()?;
            note.blocked = restore_blocker(&path);
            note.file = file;
            Some(note)
        })
        .collect()
}

fn is_snapshot(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(EXTENSION) && !name.contains(['/', '\\'])
}

/// Snapshot file names, oldest first.
fn snapshot_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).map_or_default(|d| {
        d.flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| is_snapshot(n))
            .collect()
    });
    names.sort();
    names
}

fn restore_blocker(path: &Path) -> Option<String> {
    let check = || -> rusqlite::Result<(String, usize)> {
        // Never creates one, in case it was tidied away since it was listed.
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::default() - OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        let check = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        let version = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        Ok((check, version))
    };
    match check() {
        Ok((check, _)) if check != "ok" => Some("this snapshot is damaged".to_owned()),
        Ok((_, version)) if version > schema::latest() => {
            Some("this snapshot is from a newer version of the app".to_owned())
        }
        Ok(_) => None,
        Err(_) => Some("this snapshot can't be read".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_see_each_operation_as_it_is_stored() {
        for &op in SnapshotOp::ALL {
            assert_eq!(serde_json::to_value(op).unwrap(), op.as_str());
        }
    }
}
