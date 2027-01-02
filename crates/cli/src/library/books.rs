//! Adding, listing, editing and removing books.

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;
use parallax_convert::amazon::ChildProcess;
use parallax_core::ingest::import_file;
use parallax_epub::{Contributor, MetadataEdit};
use parallax_library::{BookId, ImportOutcome, Library, SnapshotOp};
use serde::Serialize;

use crate::output::{Output, failure, print_json, success, table};

#[derive(Args)]
pub struct EditArgs {
    id: BookId,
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

/// What adding one file did, for `--json`.
#[derive(Serialize)]
struct AddedFile<'a> {
    file: &'a Path,
    result: Result<ImportOutcome, String>,
}

pub fn add(lib: &mut Library, files: &[PathBuf], output: Output) -> Result<()> {
    let amazon = ChildProcess::current()?;
    let mut added = Vec::new();
    for file in files {
        let outcome = import_file(lib, &amazon, file);
        if output.is_json() {
            added.push(AddedFile {
                file,
                result: outcome.map_err(|e| e.to_string()),
            });
            continue;
        }
        match outcome {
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
    if output.is_json() {
        return print_json(&added);
    }
    Ok(())
}

pub fn ls(lib: &Library, output: Output) -> Result<()> {
    let books = lib.books()?;
    if output.is_json() {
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

pub fn edit(lib: &mut Library, args: EditArgs, output: Output) -> Result<()> {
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
                        role: role.trim().to_lowercase().into(),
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
    if output.is_json() {
        return print_json(&book);
    }
    println!("{} #{} {}", success("updated"), book.id, book.title);
    Ok(())
}

pub fn rm(lib: &mut Library, id: BookId, output: Output) -> Result<()> {
    let book = lib.book(id)?;
    lib.snapshot(SnapshotOp::Remove, Some(&book.title))?;
    lib.remove(id)?;
    if output.is_json() {
        return print_json(&book);
    }
    println!("{} #{id}", success("removed"));
    Ok(())
}
