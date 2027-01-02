//! `parallax-cli send`, and how every send to a Kobo is reported and finished.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Args;
use parallax_convert::ToKepub;
use parallax_core::kobo::send::send_books;
use parallax_core::transfer::SendOutcome;
use parallax_device_kobo::KoboDevice;

use crate::kobo::find_kobo;
use crate::output::{Output, Reporter, print_json, success, table, warning};

#[derive(Args)]
pub struct SendArgs {
    /// EPUB, KEPUB or Amazon (AZW3, MOBI, AZW, PRC, KFX) files.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Mount point of the Kobo (default: the first mounted one found).
    #[arg(long)]
    mount: Option<PathBuf>,
    /// Leave the Kobo mounted afterwards.
    #[arg(long)]
    no_eject: bool,
}

pub fn run(args: &SendArgs, output: Output) -> Result<()> {
    let SendArgs {
        files,
        mount,
        no_eject,
    } = args;
    let kobo = find_kobo(mount.as_deref())?;
    let progress = Reporter::new(output);
    let outcomes = send_books(&kobo, &ToKepub::locate()?, files, |p| progress.send(p));
    drop(progress);
    finish_send(&kobo, &outcomes, *no_eject, output)
}

pub fn print_sent(outcomes: &[SendOutcome], output: Output) -> Result<()> {
    if output.is_json() {
        print_json(&outcomes)?;
    } else if !outcomes.is_empty() {
        let mut rows = table(&["Status", "Book", "Destination / error"]);
        for outcome in outcomes {
            let (status, detail) = match &outcome.result {
                Ok(sent) if sent.details_only => (
                    success("updated"),
                    format!(
                        "{} (original CBZ: title, author and series only; pages and cover unchanged)",
                        sent.device_path
                    ),
                ),
                Ok(sent) if sent.skipped_pages.is_empty() => {
                    (success("sent"), sent.device_path.to_string())
                }
                Ok(sent) => (
                    warning("sent"),
                    format!(
                        "{} (left out damaged pages: {})",
                        sent.device_path,
                        sent.skipped_pages.join(", ")
                    ),
                ),
                Err(error) => (warning("failed"), error.to_string()),
            };
            rows.add_row([status, outcome.source.clone(), detail]);
        }
        println!("{rows}");
    }
    Ok(())
}

/// Prints what was sent, then ejects the Kobo unless it should stay or nothing
/// was sent.
pub fn finish_send(
    kobo: &KoboDevice,
    outcomes: &[SendOutcome],
    no_eject: bool,
    output: Output,
) -> Result<()> {
    let failed = outcomes.iter().filter(|o| o.result.is_err()).count();
    print_sent(outcomes, output)?;
    if !no_eject && failed < outcomes.len() {
        kobo.eject()?;
        eprintln!("Ejected. Unplug the Kobo and let it import the new books.");
    }
    if failed > 0 {
        bail!("{failed} of {} books failed", outcomes.len());
    }
    Ok(())
}
