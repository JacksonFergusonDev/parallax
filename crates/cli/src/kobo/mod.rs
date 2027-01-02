//! `parallax-cli kobo …`: what's on a Kobo, and changing it directly.

mod backups;
mod books;
mod collections;
mod stats;
mod upkeep;

use crate::output::Output;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use parallax_device::ContentId;
use parallax_device_kobo::{KoboDb, KoboDevice, onboard_content_id};
use parallax_library::Library;

use crate::paths::library_root;
use books::StatusArgs;
use collections::CollectionCommand;

// Commands with several arguments keep them in a struct beside their handler.
// Those structs have no doc comments, which would replace the help here.
#[derive(Subcommand)]
pub enum KoboCommand {
    /// List books on the device.
    Ls(Source),
    /// List collections on the device.
    Collections(Source),
    /// Remove books from the device (files and database rows). Writes, with a backup.
    Rm {
        /// Paths on the device (e.g. `KEpub/Dune - Frank Herbert.kepub.epub`) or ContentIDs.
        #[arg(required = true)]
        books: Vec<String>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Change collections on the device. Writes, with a backup.
    #[command(subcommand)]
    Collection(CollectionCommand),
    /// Turn the device's folders (e.g. `KEpub/Fantasy`) into collections.
    Folders {
        /// Create the collections; without this, only shows what would happen.
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Delete macOS `._*` clutter from the device.
    Tidy {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Report entries whose file is gone, files not imported, duplicate
    /// collections and leftover cover images. Only reads the device.
    Check {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Delete cached covers of books no longer on the device.
    CleanImages {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Merge collections that exist more than once. Writes, with a backup.
    MergeCollections {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Set books' reading status. Writes, with a backup.
    Status(StatusArgs),
    /// List probable duplicate books on the device. Only reads it.
    Duplicates {
        #[arg(long)]
        mount: Option<PathBuf>,
        /// Library holding dismissed groups (default: the app's).
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// What Parallax has done to the device, from its `/.parallax/` records.
    History {
        #[arg(long)]
        mount: Option<PathBuf>,
        /// How many log entries to show, newest first.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Ask Kobo whether newer software is available for the connected Kobo.
    /// Sends Kobo the model and current version, not the serial number.
    Firmware {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Save a device report: model, firmware and database layout, without
    /// book titles, serial number or reading data. Send it to whoever adds
    /// support for new Kobos. Only reads the device.
    Report {
        #[arg(long)]
        mount: Option<PathBuf>,
        /// Where to save it (default: print it).
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Reading statistics: time read, books in progress, books finished by
    /// year, and KOReader time if recorded. Only reads the device.
    Stats {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// List database backups for the connected device.
    Backups {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Put a database backup back on the device.
    Restore {
        /// Backup file (default: the newest for this device).
        backup: Option<PathBuf>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
}

#[derive(Args)]
pub struct Source {
    /// Mount point of the Kobo (default: the first mounted one found).
    #[arg(long, conflicts_with = "db")]
    mount: Option<PathBuf>,
    /// Read a KoboReader.sqlite file directly instead of a device.
    #[arg(long)]
    db: Option<PathBuf>,
}

impl Source {
    fn open(&self) -> Result<KoboDb> {
        if let Some(db) = &self.db {
            return KoboDb::open_read_only(db).with_context(|| format!("opening {}", db.display()));
        }
        Ok(find_kobo(self.mount.as_deref())?.open_db()?)
    }
}

pub fn run(command: KoboCommand, output: Output) -> Result<()> {
    match command {
        KoboCommand::Ls(source) => books::ls(&source, output),
        KoboCommand::Collections(source) => collections::ls(&source, output),
        KoboCommand::Rm { books, mount } => books::rm(&books, mount.as_deref(), output),
        KoboCommand::Collection(command) => collections::change(command, output),
        KoboCommand::Folders { apply, mount } => {
            collections::folders(apply, mount.as_deref(), output)
        }
        KoboCommand::Tidy { mount } => upkeep::tidy(mount.as_deref(), output),
        KoboCommand::Check { mount } => upkeep::check(mount.as_deref(), output),
        KoboCommand::CleanImages { mount } => upkeep::clean_images(mount.as_deref(), output),
        KoboCommand::MergeCollections { mount } => collections::merge(mount.as_deref(), output),
        KoboCommand::Status(args) => books::status(&args, output),
        KoboCommand::Duplicates { mount, library } => {
            books::duplicates(mount.as_deref(), library, output)
        }
        KoboCommand::History { mount, limit } => upkeep::history(mount.as_deref(), limit, output),
        KoboCommand::Firmware { mount } => upkeep::firmware(mount.as_deref(), output),
        KoboCommand::Report { mount, out } => {
            upkeep::report(mount.as_deref(), out.as_deref(), output)
        }
        KoboCommand::Stats { mount } => stats::run(mount.as_deref(), output),
        KoboCommand::Backups { mount } => backups::ls(mount.as_deref(), output),
        KoboCommand::Restore { backup, mount } => {
            backups::restore(backup, mount.as_deref(), output)
        }
    }
}

/// The Kobo at `mount`, or the first mounted one found.
pub fn find_kobo(mount: Option<&Path>) -> Result<KoboDevice> {
    match mount {
        Some(mount) => Ok(KoboDevice::open(mount)?),
        None => KoboDevice::detect_mounted()
            .into_iter()
            .next()
            .context("no Kobo found; connect it and tap Connect"),
    }
}

/// Accepts a device path (`KEpub/x.kepub.epub`) or a full ContentID.
fn content_id_for(book: &str) -> ContentId {
    if book.starts_with("file://") {
        book.into()
    } else {
        onboard_content_id(&book.trim_start_matches('/').into())
    }
}

/// [`content_id_for`] each book.
pub fn content_ids(books: &[String]) -> Vec<ContentId> {
    books.iter().map(|b| content_id_for(b)).collect()
}

/// The app's library, or `None` if it can't be opened: these commands can do
/// without it. Not finding the data folder is still an error.
fn app_library() -> Result<Option<Library>> {
    Ok(Library::open(library_root(None)?).ok())
}
