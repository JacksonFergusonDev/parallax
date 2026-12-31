//! Workflows shared by the CLI and the desktop app. Those for one kind of device are
//! under [`kobo`] and [`kindle`].

pub mod annotations;
pub mod app_data;
pub mod calibre;
pub mod comics;
pub mod covers;
pub mod device_books;
pub mod duplicates;
pub mod enhance;
pub mod export;
pub mod genres;
pub mod goodreads;
pub mod goodreads_insights;
pub mod health;
pub mod highlights;
pub mod ingest;
pub mod kindle;
pub mod kobo;
pub mod review;
pub mod settings;
pub mod transfer;
pub mod tune_up;
pub mod watch;
mod wire;
