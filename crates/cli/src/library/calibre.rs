//! `library from-calibre`.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use parallax_convert::amazon::ChildProcess;
use parallax_core::calibre;
use parallax_library::Library;

use crate::output::{Output, Reporter, failure, print_json, success, warning};

pub fn run(lib: &mut Library, path: Option<PathBuf>, dry_run: bool, output: Output) -> Result<()> {
    let root = match path {
        Some(p) => p,
        None => calibre::default_library().context("no calibre library found; pass its folder")?,
    };
    let books = calibre::read_library(&root)?;
    let plan = calibre::preview(lib, &books);
    if dry_run {
        if output.is_json() {
            return print_json(&plan);
        }
        println!("{}: {} books", root.display(), plan.total);
        println!("  {} to import", plan.new);
        println!("  {} already in your library", plan.already);
        for (formats, n) in &plan.no_epub {
            println!("  {n} without an EPUB ({formats})");
        }
        return Ok(());
    }
    let progress = Reporter::new(output);
    let amazon = ChildProcess::current()?;
    let outcomes = calibre::import(lib, &amazon, &books, |i, n, title| {
        progress.update(i.saturating_sub(1), n, &format!("importing {title}"));
    });
    drop(progress);
    if output.is_json() {
        return print_json(&outcomes);
    }
    let (mut added, mut matched, mut skipped, mut failed) = (0, 0, 0, 0);
    for o in &outcomes {
        match &o.result {
            Ok(calibre::CalibreImport::Added { book_id }) => {
                added += 1;
                println!("{}    #{book_id} {}", success("added"), o.title);
            }
            Ok(calibre::CalibreImport::Matched { .. }) => matched += 1,
            Ok(calibre::CalibreImport::Skipped { reason }) => {
                skipped += 1;
                println!("{}  {} ({reason})", warning("skipped"), o.title);
            }
            Err(e) => {
                failed += 1;
                eprintln!("{}   {}: {e}", failure("FAILED"), o.title);
            }
        }
    }
    println!(
        "{added} added, {matched} already in your library, {skipped} skipped, {failed} failed"
    );
    if failed > 0 {
        bail!("{failed} books could not be imported");
    }
    Ok(())
}
