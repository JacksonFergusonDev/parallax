//! `library annotations`: one book's highlights and notes.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args;
use parallax_core::annotations::AnnotationFormat as Format;
use parallax_library::Library;

use crate::output::success;

#[derive(Args)]
pub struct AnnotationsArgs {
    id: i64,
    /// Markdown (default) or JSON.
    #[arg(long, value_enum, default_value_t = FormatArg::Markdown)]
    format: FormatArg,
    /// Write to this file instead of printing.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FormatArg {
    Markdown,
    Json,
}

impl From<FormatArg> for Format {
    fn from(format: FormatArg) -> Self {
        match format {
            FormatArg::Markdown => Self::Markdown,
            FormatArg::Json => Self::Json,
        }
    }
}

pub fn run(lib: &Library, args: &AnnotationsArgs) -> Result<()> {
    let id = args.id;
    let book = lib.book(id)?;
    let items = lib.annotations(id)?;
    let own = lib.parallax_highlights(id)?;
    let text = Format::from(args.format).write(&book, &items, &own);
    match &args.out {
        Some(path) => {
            std::fs::write(path, text).with_context(|| path.display().to_string())?;
            println!(
                "{} {} annotations to {}",
                success("saved"),
                items.len() + own.len(),
                path.display()
            );
        }
        None => print!("{text}"),
    }
    Ok(())
}
