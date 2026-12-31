//! Lending the library to longer work, one short step at a time.

use crate::Library;

/// A library that work borrows only for the moments it needs it.
///
/// Converting, copying to a device and sending email take far longer than the
/// reads and writes around them. Work that takes a handle does those between
/// steps, so whoever shares the library isn't kept waiting. Anything can change
/// between two steps: a step that writes checks that what it's about is still
/// there.
pub trait LibraryHandle {
    /// Runs `step` with the library to itself. Keep it short, and never wait
    /// for a device, another process or the network inside it.
    fn with<T>(&mut self, step: impl FnOnce(&mut Library) -> T) -> T;
}

/// For a caller with the library to itself, such as the CLI.
impl LibraryHandle for Library {
    fn with<T>(&mut self, step: impl FnOnce(&mut Library) -> T) -> T {
        step(self)
    }
}
