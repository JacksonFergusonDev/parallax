//! Adding, listing, editing and removing books.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use parallax_convert::amazon::ChildProcess;
use parallax_core::ingest::import_file;
use parallax_epub::{Contributor, MetadataEdit};
use parallax_library::{ImportOutcome, Library, SnapshotOp};

use crate::output::{failure, print_json, success, table};

#[derive(Args)]
pub struct EditArgs {
    id: i64,
    #[arg(long)]
    title: Option<String>,
    /// Repeat for several authors.
    #[arg(long = "author")]
    authors: Vec<String>,
    /// Empty string clears the series.
    #[arg(long)]
    series: Option<String>,
    #[arg(long)]
    index: Option<String>,
    /// Repeat for several tags; replaces existing tags.
    #[arg(long = "tag")]
    tags: Vec<String>,
    /// `Name=role` with a MARC relator code (trl translator, ill
    /// illustrator, edt editor, nrt narrator); repeat for several;
    /// replaces existing contributors. `--contributor ""` clears them.
    #[arg(long = "contributor")]
    contributors: Vec<String>,
}

pub fn add(lib: &mut Library, files: &[PathBuf]) -> Result<()> {
    let amazon = ChildProcess::current()?;
    for file in files {
        match import_file(lib, &amazon, file) {
            Ok(ImportOutcome::Added {
                book,
                possible_duplicate_of,
            }) => {
                let dup = possible_duplicate_of
                    .map_or_default(|id| format!(" (possible duplicate of #{id})"));
                println!("{} #{} {}{dup}", success("added"), book.id, book.title);
            }
            Ok(ImportOutcome::AlreadyInLibrary { book }) => {
                println!("already in library as #{} {}", book.id, book.title);
            }
            Err(e) => eprintln!("{} {}: {e}", failure("FAILED"), file.display()),
        }
    }
    Ok(())
}

pub fn ls(lib: &Library, json: bool) -> Result<()> {
    let books = lib.books()?;
    if json {
        return print_json(&books);
    }
    if !books.is_empty() {
        let mut rows = table(&["ID", "Title", "Authors", "Series", "Number"]);
        for b in &books {
            rows.add_row([
                b.id.to_string(),
                b.title.clone(),
                b.authors.join(", "),
                b.series.clone().unwrap_or_default(),
                b.series_index.clone().unwrap_or_default(),
            ]);
        }
        println!("{rows}");
    }
    println!("{} books", books.len());
    Ok(())
}

pub fn edit(lib: &mut Library, args: EditArgs) -> Result<()> {
    let EditArgs {
        id,
        title,
        authors,
        series,
        index,
        tags,
        contributors,
    } = args;
    let current = lib.book(id)?.edit();
    let contributors = if contributors.is_empty() {
        current.contributors
    } else {
        Some(
            contributors
                .iter()
                .filter(|c| !c.trim().is_empty())
                .map(|c| match c.rsplit_once('=') {
                    Some((name, role)) => Ok(Contributor {
                        name: name.trim().to_owned(),
                        role: role.trim().to_lowercase(),
                    }),
                    None => Err(anyhow::anyhow!("expected Name=role, got {c:?}")),
                })
                .collect::<Result<Vec<_>>>()?,
        )
    };
    let edit = MetadataEdit {
        title: title.unwrap_or(current.title),
        authors: if authors.is_empty() {
            current.authors
        } else {
            authors
        },
        series_index: index.or(current.series_index),
        series: series.or(current.series),
        tags: if tags.is_empty() { current.tags } else { tags },
        contributors,
    };
    let book = lib.update(id, &edit)?;
    println!("{} #{} {}", success("updated"), book.id, book.title);
    Ok(())
}

pub fn rm(lib: &mut Library, id: i64) -> Result<()> {
    let title = lib.book(id)?.title;
    lib.snapshot(SnapshotOp::Remove, Some(&title))?;
    lib.remove(id)?;
    println!("{} #{id}", success("removed"));
    Ok(())
}
