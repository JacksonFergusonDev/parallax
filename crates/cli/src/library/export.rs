//! Saving books out of the library with their edits applied.

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;
use parallax_convert::Kepubify;
use parallax_core::export::{
    BookFormat, Destination, ExportOptions, PRESETS, export_books, preset,
};
use parallax_core::kobo::send::kepub_options;
use parallax_library::Library;

use super::ids_or_all;
use crate::output::{print_json, success};

#[derive(Args)]
pub struct SaveArgs {
    ids: Vec<i64>,
    /// The folder, or with --zip the archive file, to save to.
    #[arg(long)]
    to: PathBuf,
    /// How to organise books: author, author-series, genre, series or flat.
    #[arg(long, default_value = "author", conflicts_with = "template")]
    organise: String,
    /// File names, such as "{genre}/{author}/{title}", in place of --organise.
    #[arg(long)]
    template: Option<String>,
    /// epub, or kepub to convert books as they are for a Kobo. Comics stay CBZ.
    #[arg(long, default_value = "epub")]
    format: String,
    /// Save into one ZIP archive at --to.
    #[arg(long)]
    zip: bool,
}

pub fn one(lib: &mut Library, id: i64, out: &Path, json: bool) -> Result<()> {
    let book = lib.export(id, out)?;
    if json {
        return print_json(&serde_json::json!({ "book": book, "path": out }));
    }
    println!("exported #{} {} to {}", book.id, book.title, out.display());
    Ok(())
}

pub fn save(lib: &mut Library, args: SaveArgs, json: bool) -> Result<()> {
    let SaveArgs {
        ids,
        to,
        organise,
        template,
        format,
        zip,
    } = args;
    let ids = ids_or_all(lib, ids)?;
    let template = match template {
        Some(template) => template,
        None => preset(&organise)
            .ok_or_else(|| {
                let names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
                anyhow::anyhow!("--organise is one of {}", names.join(", "))
            })?
            .to_owned(),
    };
    let format =
        BookFormat::parse(&format).ok_or_else(|| anyhow::anyhow!("--format is epub or kepub"))?;
    let converter = match format {
        BookFormat::Kepub => Some(Kepubify::locate()?.with_options(kepub_options(lib))),
        BookFormat::Epub => None,
    };
    let destination = if zip {
        Destination::Archive(to)
    } else {
        Destination::Folder(to)
    };
    let options = ExportOptions {
        template,
        format,
        settings: None,
    };
    let saved = export_books(
        lib,
        &ids,
        &options,
        &destination,
        converter
            .as_ref()
            .map(|c| c as &(dyn parallax_convert::Converter + Sync)),
        |_, _| {},
    )
    .map_err(anyhow::Error::msg)?;
    if json {
        return print_json(&saved);
    }
    for s in &saved {
        match &s.result {
            Ok(path) => {
                println!("{} #{} {} → {path}", success("saved"), s.book_id, s.title);
            }
            Err(e) => eprintln!("failed #{} {}: {e}", s.book_id, s.title),
        }
    }
    Ok(())
}
