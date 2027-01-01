//! Library workflows for Kobos: listing, sending, updating and importing
//! books, collections and grouping rules, and copying reading data back.
//!
//! Kobo and Kindle workflows never import each other. What both need is in
//! `device_books`, `transfer` and `comics`.

pub mod annotations;
pub mod catalog;
pub mod collections;
pub mod comics;
pub mod connect;
pub mod firmware;
pub mod genres;
pub mod import;
pub mod layout;
pub mod reading;
pub mod rules;
pub mod send;
pub mod stats;
pub mod upkeep;

/// Why something that needs both the Kobo and the library failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Device(#[from] parallax_device_kobo::Error),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
}
