//! The library, shared by every window and background thread.
//!
//! # Locks
//!
//! SQLite is one connection behind one mutex, so the library is held only for
//! short steps: reads, writes and renames. Converting, preparing comics, copying
//! to devices, email and lookups happen between steps, with files kept in place
//! by [holds](parallax_library::FileHolds). Work in the core crates gets it
//! through [`LibraryHandle`].
//!
//! Take locks in this order, skipping any you don't need:
//!
//! 1. a device's turn ([`Devices`](crate::connected::Devices)), kept for a whole
//!    operation on it;
//! 2. the library;
//! 3. the map of open books ([`OpenBooks`](crate::reader::OpenBooks));
//! 4. a reader's file.
//!
//! So nothing waits for a device with the library in hand, and nothing waits for
//! the library with a reader's file. The rest are leaves, let go before anything
//! else is taken: Kindles' cached headers, MTP connections, what a busy device
//! last said about itself, settings' and holds' own counts.
//!
//! File holds aren't locks. They're taken with the library in hand, and whoever
//! waits for one has let go of the library ([`SharedLibrary::lock_unread`]) and
//! has no device's turn. So whoever has a hold can always finish, even one
//! waiting for a turn.
//!
//! A command that carries books' ids from one step to a later one, or while it
//! waits for a device, first takes [`SharedLibrary::hold_ids`]. Ids aren't
//! reused, but going back to a snapshot can change what one means if an older
//! version did, so that waits for every hold.
//!
//! Nothing waits for the library or a device on the main thread, which draws
//! every window, or on an async worker, of which there are few: commands that
//! need either go through [`blocking`].

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use parallax_library::{BookId, FileHold, Library, LibraryHandle};

use crate::blocking::blocking;
use crate::error::CmdResult;

/// The one open library. Clones share it.
#[derive(Clone)]
pub struct SharedLibrary(Arc<Mutex<Library>>);

impl SharedLibrary {
    pub fn new(library: Library) -> Self {
        Self(Arc::new(Mutex::new(library)))
    }

    /// Waits for the library and holds it until the guard is dropped.
    pub fn lock(&self) -> MutexGuard<'_, Library> {
        // A panic while holding the lock can't leave the library inconsistent
        // (every write is a single SQLite statement or transaction).
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Like [`SharedLibrary::lock`], once nothing is reading the files of these
    /// books, or with `None` of any book. They stay unread until the guard is
    /// dropped, so they can be moved.
    pub fn lock_unread(&self, ids: Option<&[BookId]>) -> MutexGuard<'_, Library> {
        // The ids mustn't become other books' while this waits.
        let _hold = ids.map(|_| self.hold_ids());
        loop {
            let library = self.lock();
            let holds = library.file_holds();
            if !holds.any(ids) {
                return library;
            }
            drop(library);
            holds.wait(ids);
        }
    }

    /// Keeps every id meaning the same book until this is dropped; see
    /// [`Library::hold_ids`].
    pub fn hold_ids(&self) -> FileHold {
        self.lock().hold_ids()
    }

    /// Runs `work` off the main thread, holding the library throughout, so for
    /// one short step.
    pub async fn run_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Library) -> CmdResult<T> + Send + 'static,
    ) -> CmdResult<T> {
        let library = self.clone();
        blocking(move || work(&mut library.lock())).await
    }
}

impl LibraryHandle for SharedLibrary {
    fn with<T>(&mut self, step: impl FnOnce(&mut Library) -> T) -> T {
        step(&mut self.lock())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::thread;

    use super::*;

    #[test]
    fn a_book_being_read_is_moved_once_that_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::open(dir.path().join("library")).unwrap();
        let book =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
        library.import(&book).unwrap();
        let id = library.books().unwrap()[0].id;
        let library = SharedLibrary::new(library);

        let source = library.lock().source(id).unwrap();
        thread::scope(|s| {
            let removing = s.spawn(|| library.lock_unread(Some(&[id])).remove(id));
            // Whether or not the removal is waiting yet, the library is free
            // for others and the book is still there.
            assert!(library.lock().book(id).is_ok());
            source.export(&dir.path().join("out.epub"), None).unwrap();
            drop(source);
            removing.join().unwrap().unwrap();
        });
        assert!(library.lock().book(id).is_err());
    }
}
