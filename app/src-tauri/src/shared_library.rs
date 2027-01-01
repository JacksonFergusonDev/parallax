//! The library, shared by every window and background thread.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use parallax_library::Library;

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

    /// Runs `work` off the main thread, holding the library throughout.
    pub async fn run_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Library) -> CmdResult<T> + Send + 'static,
    ) -> CmdResult<T> {
        let library = self.clone();
        blocking(move || work(&mut library.lock())).await
    }
}
