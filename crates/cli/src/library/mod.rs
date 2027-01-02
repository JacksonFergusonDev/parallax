//! `parallax-cli library …`: the library shared with the desktop app.

mod annotations;
mod books;
mod calibre;
mod checks;
mod covers;
mod enhance;
mod export;
mod genres;
mod highlights;
mod kobo;
mod rules;
mod search;
mod settings;
mod snapshots;

use crate::output::Output;
use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use parallax_library::{BookId, Library};

use crate::paths::library_root;

// Commands with several arguments keep them in a struct beside their handler.
// Those structs have no doc comments, which would replace the help here.
#[derive(Subcommand)]
pub enum LibraryCommand {
    /// Import EPUB files, or Amazon books (AZW3, MOBI, AZW, PRC, KFX), which
    /// are converted to EPUB.
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// List books.
    Ls,
    /// Search inside every book for words or a phrase.
    Search(search::SearchArgs),
    /// Edit a book's metadata. Unspecified fields keep their values.
    Edit(books::EditArgs),
    /// Remove a book from the library (not from devices). Can be undone with
    /// `restore`.
    Rm { id: BookId },
    /// List the points the library can go back to.
    Snapshots,
    /// Go back to a snapshot. How the library is now is saved as one first.
    Restore {
        /// Snapshot file name, from `snapshots`.
        file: String,
    },
    /// Search online for covers for a book.
    Covers { id: BookId },
    /// Upscale a book's cover into an image file, leaving the book alone.
    Upscale(covers::UpscaleArgs),
    /// Replace a book's cover from a URL or image file, or reset it.
    Cover(covers::CoverArgs),
    /// Re-send books already on the Kobo with their latest edits, keeping
    /// reading progress. A comic on the Kobo as its original CBZ gets only
    /// its title, author and series updated. Writes, with a backup.
    Update(kobo::UpdateArgs),
    /// Write a book with its edits applied (what a device receives, before KEPUB conversion).
    Export { id: BookId, out: PathBuf },
    /// Save books with their edits to a folder, or one ZIP archive that
    /// Parallax can import again (the app's Export Library). No ids saves
    /// every book.
    Save(export::SaveArgs),
    /// Automatic grouping rules (series/tag/author/genre → collection).
    #[command(subcommand)]
    Rules(rules::RulesCommand),
    /// List probable duplicate books in the library.
    Duplicates,
    /// Print or save one book's highlights and notes (made in Parallax, or
    /// copied from a device by `reconcile` or when the app sees it).
    Annotations(annotations::AnnotationsArgs),
    /// List, search and export every highlight and note in the library, made
    /// in Parallax or copied from a Kobo or Kindle.
    Highlights(highlights::Args),
    /// Find broken links and cover pages that can be put right. Originals are
    /// never changed: repairs are made in the copies read, sent and exported.
    Repair {
        /// Library book ids; all books if none.
        ids: Vec<BookId>,
        /// Repair the books found (the default only lists them).
        #[arg(long)]
        apply: bool,
    },
    /// Check every book: covers, authors, series numbers and gaps, and EPUB
    /// structure (missing files, broken links, clutter, DRM).
    Check,
    /// What the app would raise about these books if they had just been added.
    Review { ids: Vec<BookId> },
    /// Look up missing metadata online, using clues from a connected Kobo
    /// when available. Shows proposals; --apply saves the confident ones.
    Enhance(enhance::EnhanceArgs),
    /// Show or change a setting (google_books_key, metron_token).
    Setting(settings::SettingArgs),
    /// Add books from the Kobo to the library (all sideloaded EPUBs, or the
    /// given device paths). Only reads the Kobo.
    FromKobo {
        /// Device paths (`KEpub/…`) or ContentIDs; all books if none.
        books: Vec<String>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Use standard genre names: rename genre tags written other ways
    /// ("sci-fi" → "Science Fiction") and, with a Kobo connected, its genre
    /// collections. Shows the changes; --apply makes them.
    Genres(genres::GenresArgs),
    /// Import a calibre library: EPUBs (or KEPUBs or Amazon formats, converted)
    /// with calibre's metadata and covers. Only reads the calibre library; books already here are matched.
    FromCalibre {
        /// The calibre library folder (the one with metadata.db); calibre's
        /// current library if omitted.
        path: Option<PathBuf>,
        /// Show what would be imported without importing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Do what the app does when a Kobo connects, following its Settings.
    /// Writes, with a backup.
    ///
    /// Applies series, grouping rules, saved places and the reading layout to
    /// books on the Kobo, copies reading progress and highlights into the
    /// library, and keeps each book's place the same on the Kobo and in the
    /// desktop reader. Leaves out what's turned off in the app's Settings.
    Reconcile {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Send books to the Kobo with their edited metadata, then eject. Writes files.
    ///
    /// Your grouping rules then add books to collections the Kobo already has,
    /// unless you've turned that off in the app's Settings. Collections are
    /// changed with a backup.
    Send(kobo::SendArgs),
}

pub fn run(library: Option<PathBuf>, command: LibraryCommand, output: Output) -> Result<()> {
    let mut lib = Library::open(library_root(library)?)?;
    let lib = &mut lib;
    match command {
        LibraryCommand::Add { files } => books::add(lib, &files, output),
        LibraryCommand::Ls => books::ls(lib, output),
        LibraryCommand::Search(args) => search::run(lib, &args, output),
        LibraryCommand::Edit(args) => books::edit(lib, args, output),
        LibraryCommand::Rm { id } => books::rm(lib, id, output),
        LibraryCommand::Snapshots => snapshots::ls(lib, output),
        LibraryCommand::Restore { file } => snapshots::restore(lib, &file, output),
        LibraryCommand::Covers { id } => covers::search(lib, id, output),
        LibraryCommand::Upscale(args) => covers::upscale(lib, &args, output),
        LibraryCommand::Cover(args) => covers::set(lib, args, output),
        LibraryCommand::Update(args) => kobo::update(lib, &args, output),
        LibraryCommand::Export { id, out } => export::one(lib, id, &out, output),
        LibraryCommand::Save(args) => export::save(lib, args, output),
        LibraryCommand::Rules(command) => rules::run(lib, command, output),
        LibraryCommand::Duplicates => checks::duplicates(lib, output),
        LibraryCommand::Annotations(args) => annotations::run(lib, &args, output),
        LibraryCommand::Highlights(args) => highlights::run(lib, args, output),
        LibraryCommand::Repair { ids, apply } => checks::repair(lib, ids, apply, output),
        LibraryCommand::Check => checks::check(lib, output),
        LibraryCommand::Review { ids } => checks::review(lib, &ids, output),
        LibraryCommand::Enhance(args) => enhance::run(lib, args, output),
        LibraryCommand::Setting(args) => settings::run(lib, args, output),
        LibraryCommand::FromKobo { books, mount } => {
            kobo::import(lib, &books, mount.as_deref(), output)
        }
        LibraryCommand::Genres(args) => genres::run(lib, &args, output),
        LibraryCommand::FromCalibre { path, dry_run } => calibre::run(lib, path, dry_run, output),
        LibraryCommand::Reconcile { mount } => kobo::reconcile(lib, mount.as_deref(), output),
        LibraryCommand::Send(args) => kobo::send(lib, args, output),
    }
}

/// The books asked for, or every book when none are.
fn ids_or_all(lib: &Library, ids: Vec<BookId>) -> Result<Vec<BookId>> {
    if ids.is_empty() {
        Ok(lib.books()?.iter().map(|b| b.id).collect())
    } else {
        Ok(ids)
    }
}
