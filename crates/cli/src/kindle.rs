//! `parallax-cli kindle …`: Kindles on a drive or over MTP, and Send to
//! Kindle by email.

use std::fmt::Display;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clap::Subcommand;
use parallax_core::device_books::DeviceImport;
use parallax_core::kindle::email::{self, EmailSettings};
use parallax_core::kindle::{self, SendOptions};
use parallax_core::settings::KINDLE_PAGE_NUMBERS;
use parallax_core::transfer::SendOutcome;
use parallax_device::{ContentId, DeviceAddress, DeviceInfo};
use parallax_device_kindle::detect::{self, Unavailable};
use parallax_device_kindle::{Connections, KindleDevice, MetaCache};
use parallax_library::{BookId, Library};

use crate::output::{Output, Reporter, print_json, success, table, warning};
use crate::paths::library_root;

#[derive(Subcommand)]
pub enum KindleCommand {
    /// List books on the Kindle with their reading progress. Only reads it.
    Ls {
        #[arg(long)]
        device: Option<String>,
    },
    /// Send library books to the Kindle as AZW3. Writes files.
    Send {
        /// Library book ids.
        #[arg(required = true)]
        ids: Vec<BookId>,
        /// Send again over copies already there, keeping the Kindle's place.
        #[arg(long)]
        update: bool,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Copy book files (AZW3, MOBI, PDF…) to the Kindle as they are. Writes files.
    SendFiles {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long)]
        device: Option<String>,
    },
    /// Remove books from the Kindle with their sidecar files and covers. Writes.
    Rm {
        /// Paths on the Kindle, e.g. `documents/Dune - Frank Herbert.azw3`.
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Add books from the Kindle to the library. Only reads the Kindle.
    Import {
        /// Paths on the Kindle; all books when none are given.
        paths: Vec<String>,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Put back covers Amazon replaced, and copy reading progress and
    /// highlights into the library.
    Sync {
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Email library books to your Kindle address (set in the app's Settings).
    Email {
        #[arg(required = true)]
        ids: Vec<BookId>,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Close the connection (MTP) or unmount the drive.
    Eject {
        #[arg(long)]
        device: Option<String>,
    },
}

/// Kindles found under `volumes`, and MTP ones that couldn't be opened.
/// `free_from_photos` lets Parallax stop macOS's photo import service when it
/// holds one.
pub fn detect_all(
    connections: &Connections,
    volumes: &Path,
    free_from_photos: bool,
) -> (Vec<KindleDevice>, Vec<Unavailable>) {
    let mut found = detect::drives(volumes);
    let (mtp, unavailable) = connections.refresh(free_from_photos);
    found.extend(mtp);
    (found, unavailable)
}

/// Kindles found on mounted drives and over MTP, and MTP ones that couldn't be
/// opened. `free_from_photos` lets Parallax stop macOS's photo import service
/// when it holds one.
pub fn detect_mounted(
    connections: &Connections,
    free_from_photos: bool,
) -> (Vec<KindleDevice>, Vec<Unavailable>) {
    let mut found = detect::mounted_drives();
    let (mtp, unavailable) = connections.refresh(free_from_photos);
    found.extend(mtp);
    (found, unavailable)
}

/// Every connected Kindle's info, for `devices`. When `volumes` is `Some`,
/// scans that directory for drive-mode Kindles; otherwise scans mounted volumes.
pub fn infos(volumes: Option<&Path>) -> Vec<DeviceInfo> {
    let connections = Connections::default();
    let (found, unavailable) = match volumes {
        Some(dir) => detect_all(&connections, dir, true),
        None => detect_mounted(&connections, true),
    };
    let mut infos: Vec<DeviceInfo> = found.iter().map(KindleDevice::info).collect();
    for u in unavailable {
        let (_, model) = detect::model_for(&u.serial, u.product.as_deref());
        eprintln!("{model} ({}): {}", u.serial, u.reason);
    }
    infos.sort_by(|a, b| a.mount.cmp(&b.mount));
    infos
}

/// The ids of the files at `paths` on the Kindle.
fn content_ids(paths: Vec<String>) -> Vec<ContentId> {
    paths
        .into_iter()
        .map(|path| parallax_device_kindle::content_id(&path.into()))
        .collect()
}

fn find(connections: &Connections, key: Option<&str>) -> Result<KindleDevice> {
    let (found, unavailable) = detect_mounted(connections, true);
    let device = match key {
        Some(key) => found
            .into_iter()
            .find(|k| k.address().to_string() == key || *k.serial() == *key),
        None => found.into_iter().next(),
    };
    device.ok_or_else(|| match unavailable.first() {
        Some(u) => anyhow!("{}", u.reason),
        None => anyhow!("no Kindle found; connect it by USB and unlock it"),
    })
}

fn open_library(path: Option<PathBuf>) -> Result<Library> {
    let root = library_root(path)?;
    Library::open(&root).with_context(|| format!("opening the library at {}", root.display()))
}

fn print_outcomes<E: Display>(outcomes: &[SendOutcome<E>], output: Output) -> Result<()> {
    let failed = outcomes.iter().filter(|o| o.result.is_err()).count();
    if output.is_json() {
        print_json(&outcomes)?;
    } else if !outcomes.is_empty() {
        let mut rows = table(&["Status", "Book", "Destination / error"]);
        for o in outcomes {
            let (status, detail) = match &o.result {
                Ok(sent) => (success("sent"), sent.device_path.to_string()),
                Err(e) => (warning("failed"), e.to_string()),
            };
            rows.add_row([status, o.source.clone(), detail]);
        }
        println!("{rows}");
    }
    if failed > 0 {
        bail!("{failed} of {} books failed", outcomes.len());
    }
    Ok(())
}

pub fn run(command: KindleCommand, output: Output) -> Result<()> {
    let connections = Connections::default();
    match command {
        KindleCommand::Ls { device } => {
            let kindle = find(&connections, device.as_deref())?;
            let books = kindle.books(&mut MetaCache::new())?;
            let catalog = kindle::catalog(&books);
            if output.is_json() {
                return print_json(&catalog);
            }
            let mut rows = table(&["Read", "Title", "Author", "Path"]);
            for b in &catalog {
                rows.add_row([
                    format!("{}%", b.book.percent_read),
                    b.book.title.clone(),
                    b.book.author.clone().unwrap_or_default(),
                    b.book.id.to_string(),
                ]);
            }
            println!("{rows}");
        }
        KindleCommand::Send {
            ids,
            update,
            device,
            library,
        } => {
            let kindle = find(&connections, device.as_deref())?;
            let mut lib = open_library(library)?;
            let converter = parallax_convert::amazon::ChildProcess::current()?.to_azw3();
            let options = SendOptions {
                converter: &converter,
                page_numbers: KINDLE_PAGE_NUMBERS.is_on(&lib),
            };
            let progress = Reporter::new(output);
            let outcomes = if update {
                kindle::update_on_device(&mut lib, &kindle, &options, &ids, |p| progress.send(p))
            } else {
                kindle::send_library_books(&mut lib, &kindle, &options, &ids, |p| progress.send(p))
            };
            drop(progress);
            print_outcomes(&outcomes, output)?;
        }
        KindleCommand::SendFiles { files, device } => {
            let kindle = find(&connections, device.as_deref())?;
            let progress = Reporter::new(output);
            let outcomes = kindle::send_files(&kindle, &files, true, |p| progress.send(p));
            drop(progress);
            print_outcomes(&outcomes, output)?;
        }
        KindleCommand::Rm {
            paths,
            device,
            library,
        } => {
            let kindle = find(&connections, device.as_deref())?;
            let mut lib = open_library(library).ok();
            let ids: Vec<ContentId> = content_ids(paths);
            let outcomes = kindle::remove_from_device(lib.as_mut(), &kindle, &ids, |_, _| {});
            if output.is_json() {
                return print_json(&outcomes);
            }
            for o in &outcomes {
                match &o.result {
                    Ok(()) => println!("{} {}", success("removed"), o.content_id),
                    Err(e) => println!("{} {}: {e}", warning("failed"), o.content_id),
                }
            }
        }
        KindleCommand::Import {
            paths,
            device,
            library,
        } => {
            let kindle = find(&connections, device.as_deref())?;
            let mut lib = open_library(library)?;
            let books = kindle.books(&mut MetaCache::new())?;
            let converter = parallax_convert::amazon::ChildProcess::current()?;
            let progress = Reporter::new(output);
            let ids: Vec<ContentId> = content_ids(paths);
            let chosen = (!ids.is_empty()).then_some(ids.as_slice());
            let outcomes = kindle::import_from_device(
                &mut lib,
                &kindle,
                &books,
                chosen,
                &converter,
                |i, total, title| progress.update(i - 1, total, title),
            );
            drop(progress);
            if output.is_json() {
                return print_json(&outcomes);
            }
            for o in &outcomes {
                let line = match &o.result {
                    Ok(DeviceImport::Added { book_id }) => {
                        format!("{} (book {book_id})", success("added"))
                    }
                    Ok(DeviceImport::Linked { book_id }) => {
                        format!("{} (book {book_id})", success("matched"))
                    }
                    Ok(DeviceImport::Skipped { reason }) => {
                        format!("{} {reason}", warning("skipped"))
                    }
                    Err(e) => format!("{} {e}", warning("failed")),
                };
                println!("{line}: {}", o.title);
            }
        }
        KindleCommand::Sync { device, library } => {
            let kindle = find(&connections, device.as_deref())?;
            let mut lib = open_library(library)?;
            let done = kindle::reconcile(&mut lib, &kindle, &mut MetaCache::new())?;
            if output.is_json() {
                return print_json(&done);
            }
            println!(
                "Covers put back: {}. Reading progress updated: {}. Highlights and notes new or changed: {}.",
                done.thumbnails, done.reading, done.annotations
            );
        }
        KindleCommand::Email { ids, library } => {
            let mut lib = open_library(library)?;
            let settings = EmailSettings::load(&lib);
            let progress = Reporter::new(output);
            let outcomes = email::send_books(&mut lib, &settings, &ids, |p| progress.send(p))
                .map_err(anyhow::Error::msg)?;
            drop(progress);
            print_outcomes(&outcomes, output)?;
        }
        KindleCommand::Eject { device } => {
            let kindle = find(&connections, device.as_deref())?;
            match kindle.address() {
                DeviceAddress::Mtp(serial) => connections.eject(serial)?,
                DeviceAddress::Drive(_) => kindle.eject()?,
            }
            if output.is_json() {
                print_json(&serde_json::json!({ "ejected": kindle.serial() }))?;
            } else {
                eprintln!("Ejected. You can unplug the Kindle.");
            }
        }
    }
    Ok(())
}
