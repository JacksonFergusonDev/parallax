//! The books on a Kobo: listing, removing, reading status and duplicates.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::Args;
use parallax_core::duplicates::device_duplicates;
use parallax_core::kobo::catalog::remove_from_device;
use parallax_core::kobo::reading::change_reading_status;
use parallax_device::{ContentId, DeviceBook, DevicePath, ReadStatus};
use parallax_device_kobo::Resets;
use parallax_library::Library;

use super::{Source, app_library, content_ids, find_kobo};
use crate::output::{Output, failure, print_json, reasons_label, table};
use crate::paths::{backup_root, library_root};

#[derive(Args)]
pub struct StatusArgs {
    #[arg(value_enum)]
    status: StatusArg,
    /// Device paths (`KEpub/…`) or ContentIDs.
    #[arg(required = true)]
    books: Vec<String>,
    /// Also clear where the book was open (start over).
    #[arg(long)]
    reset_position: bool,
    /// Also clear the reading time.
    #[arg(long)]
    reset_time: bool,
    #[arg(long)]
    mount: Option<PathBuf>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum StatusArg {
    Unread,
    Reading,
    Finished,
}

pub fn ls(source: &Source, output: Output) -> Result<()> {
    let books = source.open()?.books()?;
    if output.is_json() {
        return print_json(&books);
    }
    if !books.is_empty() {
        let mut rows = table(&["Status", "Last read", "Title", "Author"]);
        for b in &books {
            rows.add_row([
                status_of(b),
                b.last_read
                    .map_or_default(|d| d.format("%Y-%m-%d").to_string()),
                b.title.clone(),
                b.author.clone().unwrap_or_else(|| "Unknown".into()),
            ]);
        }
        println!("{rows}");
    }
    println!("{} books", books.len());
    Ok(())
}

pub fn rm(books: &[String], mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let ids = content_ids(books);
    let mut library = app_library()?;
    let outcomes = remove_from_device(library.as_mut(), &kobo, &backup_root()?, &ids)?;
    let failed = outcomes.iter().filter(|o| o.result.is_err()).count();
    if output.is_json() {
        print_json(&outcomes)?;
    } else {
        for o in &outcomes {
            match &o.result {
                Ok(()) => println!("removed {}", o.content_id),
                Err(e) => eprintln!("{} {}: {e}", failure("FAILED"), o.content_id),
            }
        }
    }
    if failed > 0 {
        bail!("{failed} of {} books failed", outcomes.len());
    }
    Ok(())
}

pub fn status(args: &StatusArgs, output: Output) -> Result<()> {
    let kobo = find_kobo(args.mount.as_deref())?;
    let ids = content_ids(&args.books);
    let mut library = app_library()?;
    let status = match args.status {
        StatusArg::Unread => ReadStatus::Unread,
        StatusArg::Reading => ReadStatus::Reading,
        StatusArg::Finished => ReadStatus::Finished,
    };
    let n = change_reading_status(
        library.as_mut(),
        &kobo,
        &backup_root()?,
        &ids,
        status,
        Resets {
            position: args.reset_position,
            time: args.reset_time,
        },
    )?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "updated": n }));
    }
    println!("updated {n} books; eject to see the change");
    Ok(())
}

pub fn duplicates(mount: Option<&Path>, library: Option<PathBuf>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let mut lib = Library::open(library_root(library)?)?;
    let groups = device_duplicates(&mut lib, &kobo)?;
    if output.is_json() {
        return print_json(&groups);
    }
    let titles: std::collections::HashMap<ContentId, DeviceBook> = kobo
        .open_db()?
        .books()?
        .into_iter()
        .map(|b| (b.id.clone(), b))
        .collect();
    for g in &groups {
        println!("{}", reasons_label(&g.reasons));
        for m in &g.members {
            let b = &titles[&m.content_id];
            println!(
                "  {} {:<10} {:>5}  {} — {}  ({})",
                if m.remove { "remove?" } else { "keep   " },
                m.format,
                status_of(b),
                b.title,
                b.author.as_deref().unwrap_or("?"),
                b.path.as_ref().map_or(b.id.as_str(), DevicePath::as_str),
            );
        }
    }
    println!("{} groups", groups.len());
    Ok(())
}

fn status_of(b: &DeviceBook) -> String {
    match b.read_status {
        ReadStatus::Unread => "-".into(),
        ReadStatus::Reading => format!("{}%", b.percent_read),
        ReadStatus::Finished => "done".into(),
    }
}
