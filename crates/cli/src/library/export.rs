//! Saving books out of the library with their edits applied.

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;
use parallax_convert::Kepubify;
use parallax_core::export::{BookFormat, Destination, ExportOptions, Organisation, export_books};
use parallax_core::kobo::send::kepub_options;
use parallax_library::{BookId, Library};

use super::ids_or_all;
use crate::output::{Output, print_json, success};

#[derive(Args)]
pub struct SaveArgs {
    ids: Vec<BookId>,
    /// The folder, or with --zip the archive file, to save to.
    #[arg(long)]
    to: PathBuf,
    /// How to organise books.
    #[arg(long, value_enum, default_value_t = OrganiseArg::Author, conflicts_with = "template")]
    organise: OrganiseArg,
    /// File names, such as "{genre}/{author}/{title}", in place of --organise.
    #[arg(long)]
    template: Option<String>,
    /// epub, or kepub to convert books as they are for a Kobo. Comics stay CBZ.
    #[arg(long, value_enum, default_value_t = FormatArg::Epub)]
    format: FormatArg,
    /// Save into one ZIP archive at --to.
    #[arg(long)]
    zip: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum OrganiseArg {
    Author,
    AuthorSeries,
    Genre,
    Series,
    Flat,
}

impl From<OrganiseArg> for Organisation {
    fn from(organise: OrganiseArg) -> Self {
        match organise {
            OrganiseArg::Author => Self::Author,
            OrganiseArg::AuthorSeries => Self::AuthorSeries,
            OrganiseArg::Genre => Self::Genre,
            OrganiseArg::Series => Self::Series,
            OrganiseArg::Flat => Self::Flat,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FormatArg {
    Epub,
    Kepub,
}

impl From<FormatArg> for BookFormat {
    fn from(format: FormatArg) -> Self {
        match format {
            FormatArg::Epub => Self::Epub,
            FormatArg::Kepub => Self::Kepub,
        }
    }
}

pub fn one(lib: &mut Library, id: BookId, out: &Path, output: Output) -> Result<()> {
    let book = lib.export(id, out)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "book": book, "path": out }));
    }
    println!("exported #{} {} to {}", book.id, book.title, out.display());
    Ok(())
}

pub fn save(lib: &mut Library, args: SaveArgs, output: Output) -> Result<()> {
    let SaveArgs {
        ids,
        to,
        organise,
        template,
        format,
        zip,
    } = args;
    let ids = ids_or_all(lib, ids)?;
    let template = template.unwrap_or_else(|| Organisation::from(organise).template().to_owned());
    let format = BookFormat::from(format);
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
    if output.is_json() {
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
