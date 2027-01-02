//! Library books and a Kobo: sending, updating, adding from it and reconciling.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args;
use parallax_convert::Kepubify;
use parallax_core::device_books::DeviceImport;
use parallax_core::kobo::connect::{self, Done};
use parallax_core::kobo::import::import_from_device;
use parallax_core::kobo::send::{
    file_sent_books, kepub_options, send_library_books, update_on_device,
};
use parallax_library::{BookId, Library};

use crate::kobo::{content_ids, find_kobo};
use crate::output::{Output, Reporter, failure, print_json, success, warning};
use crate::paths::backup_root;
use crate::send::{finish_send, print_sent};

#[derive(Args)]
pub struct UpdateArgs {
    #[arg(required = true)]
    ids: Vec<BookId>,
    #[arg(long)]
    mount: Option<PathBuf>,
    #[arg(long)]
    no_eject: bool,
}

#[derive(Args)]
pub struct SendArgs {
    #[arg(required = true)]
    ids: Vec<BookId>,
    /// Also add the books to this collection (created if needed).
    #[arg(long)]
    collection: Option<String>,
    #[arg(long)]
    mount: Option<PathBuf>,
    #[arg(long)]
    no_eject: bool,
}

pub fn send(lib: &mut Library, args: SendArgs, output: Output) -> Result<()> {
    let SendArgs {
        ids,
        collection,
        mount,
        no_eject,
    } = args;
    let kobo = find_kobo(mount.as_deref())?;
    // Before anything is sent, so failing here can't hide what was.
    let backups = backup_root()?;
    let progress = Reporter::new(output);
    let outcomes = send_library_books(
        lib,
        &kobo,
        &Kepubify::locate()?.with_options(kepub_options(lib)),
        &ids,
        |p| progress.send(p),
    );
    drop(progress);
    let filed = file_sent_books(lib, &kobo, &backups, &outcomes, collection.as_deref());
    match filed {
        Ok(filed) => {
            if let Some(name) = collection.filter(|_| filed.collected > 0) {
                eprintln!("added to collection “{name}”");
            }
            if filed.grouped > 0 {
                eprintln!(
                    "grouping rules added {} books to collections",
                    filed.grouped
                );
            }
        }
        // Books already on the Kobo stay there, so still say which.
        Err(e) => {
            print_sent(&outcomes, output)?;
            let sent = outcomes.iter().any(|o| o.result.is_ok());
            return Err(e).context(match (sent, no_eject) {
                (true, false) => {
                    "the books were sent, but filing them into collections failed, so the Kobo wasn't ejected"
                }
                (true, true) => {
                    "the books were sent, but filing them into collections failed"
                }
                (false, _) => "no books were sent, and filing into collections failed",
            });
        }
    }
    finish_send(&kobo, &outcomes, no_eject, output)
}

pub fn update(lib: &mut Library, args: &UpdateArgs, output: Output) -> Result<()> {
    let UpdateArgs {
        ref ids,
        ref mount,
        no_eject,
    } = *args;
    let kobo = find_kobo(mount.as_deref())?;
    let progress = Reporter::new(output);
    let outcomes = update_on_device(
        lib,
        &kobo,
        &Kepubify::locate()?.with_options(kepub_options(lib)),
        &backup_root()?,
        ids,
        |p| progress.send(p),
    )?;
    drop(progress);
    finish_send(&kobo, &outcomes, no_eject, output)
}

pub fn import(
    lib: &mut Library,
    books: &[String],
    mount: Option<&Path>,
    output: Output,
) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let ids = content_ids(books);
    let progress = Reporter::new(output);
    let outcomes = import_from_device(
        lib,
        &kobo,
        (!ids.is_empty()).then_some(&ids[..]),
        |i, n, title| {
            progress.update(i.saturating_sub(1), n, &format!("importing {title}"));
        },
    )?;
    drop(progress);
    if output.is_json() {
        return print_json(&outcomes);
    }
    let (mut added, mut linked, mut skipped, mut failed) = (0, 0, 0, 0);
    for o in &outcomes {
        match &o.result {
            Ok(DeviceImport::Added { book_id }) => {
                added += 1;
                println!("{}    #{book_id} {}", success("added"), o.title);
            }
            Ok(DeviceImport::Linked { book_id }) => {
                linked += 1;
                println!("{}   #{book_id} {}", success("linked"), o.title);
            }
            Ok(DeviceImport::Skipped { reason }) => {
                skipped += 1;
                println!("{}  {} ({reason})", warning("skipped"), o.title);
            }
            Err(e) => {
                failed += 1;
                eprintln!("{}   {}: {e}", failure("FAILED"), o.title);
            }
        }
    }
    println!("{added} added, {linked} linked, {skipped} skipped, {failed} failed");
    if failed > 0 {
        bail!("{failed} books could not be imported");
    }
    Ok(())
}

pub fn reconcile(lib: &mut Library, mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let backups = backup_root()?;
    if !output.is_json() {
        connect::reconcile(lib, &kobo, &backups, print_reconciled)?;
        return Ok(());
    }
    // A failure leaves no payload, so say on stderr what was done before it.
    let mut finished = Vec::new();
    match connect::reconcile(lib, &kobo, &backups, |step| finished.push(step)) {
        Ok(done) => print_json(&done),
        Err(e) => {
            for step in finished {
                eprintln!("{}", describe(step));
            }
            Err(e.into())
        }
    }
}

/// What a finished step of `library reconcile` did.
fn print_reconciled(step: Done) {
    println!("{}", describe(step));
}

fn describe(step: Done) -> String {
    match step {
        Done::Series(n) => format!("applied series to {n} books"),
        Done::Grouped(n) => format!("grouping rules added {n} books to collections"),
        Done::Positions(n) => format!("put back the place in {n} books sent again"),
        Done::Layout(n) => format!("set the reading layout on {n} books"),
        Done::Reading(n) => format!("updated reading progress for {n} books"),
        Done::Places(places) => format!(
            "moved the place in {} books to the Kobo's and {} to the desktop reader's",
            places.to_reader, places.to_kobo
        ),
        Done::Annotations(n) => {
            format!("copied {n} new or changed highlights, notes and bookmarks")
        }
    }
}
