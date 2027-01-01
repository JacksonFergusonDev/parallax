//! Work that needs books to stay as they are between the library's own steps.
//!
//! A book's file is written once, when it's added, and after that it only ever
//! moves: into `removed/` with the book, and back. Moving it under work that is
//! reading it would fail that work, and Windows won't move a file that's open.
//! So work holds the files it reads, and moving them waits.
//!
//! Going back to a snapshot can also give an id to another book, if an older
//! version reused it (see `HIGHEST_ID`). So any hold, even one on no files at
//! all, keeps snapshots from being restored, and whoever carries ids from one
//! step to a later one takes a hold with them.
//!
//! Holds are only taken with the library in hand, and whoever waits for them
//! lets go of the library first. So once they're found free with the library in
//! hand they stay free until it's let go, and a hold's owner can always get the
//! library to finish.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::Library;
use parallax_types::BookId;

#[derive(Debug, Default)]
struct Held {
    /// Holds of any kind.
    holds: usize,
    /// Those on every book's files.
    all: usize,
    books: HashMap<BookId, usize>,
}

impl Held {
    /// Whether files of any of `ids` are held, or with `None` anything is.
    fn any(&self, ids: Option<&[BookId]>) -> bool {
        match ids {
            Some(ids) => self.all > 0 || ids.iter().any(|id| self.books.contains_key(id)),
            None => self.holds > 0,
        }
    }
}

/// The files being read now; see [`Library::file_holds`](crate::Library::file_holds).
#[derive(Debug, Default)]
pub struct FileHolds {
    held: Mutex<Held>,
    freed: Condvar,
}

impl FileHolds {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds these books' files, or with `None` every book's.
    pub(crate) fn hold(self: &Arc<Self>, books: Option<Vec<BookId>>) -> FileHold {
        let mut held = self.lock();
        held.holds += 1;
        match &books {
            Some(ids) => {
                for id in ids {
                    *held.books.entry(*id).or_default() += 1;
                }
            }
            None => held.all += 1,
        }
        drop(held);
        FileHold {
            holds: self.clone(),
            books,
        }
    }

    /// Whether files of any of these books are held, or with `None` whether
    /// anything is, so that no snapshot can be restored.
    pub fn any(&self, ids: Option<&[BookId]>) -> bool {
        self.lock().any(ids)
    }

    /// Waits until none of them are. Another hold may follow as soon as this
    /// returns, so take the library and ask [`FileHolds::any`] again. Never
    /// wait with the library in hand.
    pub fn wait(&self, ids: Option<&[BookId]>) {
        let held = self.lock();
        drop(
            self.freed
                .wait_while(held, |held| held.any(ids))
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

/// Keeps books' files where they are, and every id meaning the same book, until
/// it's dropped.
#[derive(Debug)]
pub struct FileHold {
    holds: Arc<FileHolds>,
    books: Option<Vec<BookId>>,
}

impl Drop for FileHold {
    fn drop(&mut self) {
        let mut held = self.holds.lock();
        held.holds -= 1;
        match &self.books {
            Some(ids) => {
                for id in ids {
                    if let Some(count) = held.books.get_mut(id) {
                        *count -= 1;
                        if *count == 0 {
                            held.books.remove(id);
                        }
                    }
                }
            }
            None => held.all -= 1,
        }
        drop(held);
        self.holds.freed.notify_all();
    }
}

impl Library {
    /// Which books' files are being read, for waiting until they can be moved.
    pub fn file_holds(&self) -> Arc<FileHolds> {
        self.holds.clone()
    }

    /// Keeps every book's file where it is, for reading them by path.
    pub fn hold_all_files(&self) -> FileHold {
        self.holds.hold(None)
    }

    /// Keeps these books' files where they are, for reading them by path.
    pub fn hold_files(&self, ids: Vec<BookId>) -> FileHold {
        self.holds.hold(Some(ids))
    }

    /// Keeps every id meaning the same book, for work that carries ids from one
    /// step to a later one. Books can still be edited, added and removed.
    pub fn hold_ids(&self) -> FileHold {
        self.hold_files(Vec::new())
    }
}
