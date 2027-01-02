//! `library annotations`: one book's highlights and notes.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Args;
use parallax_core::annotations::AnnotationFormat as Format;
use parallax_library::{BookId, Library};

use crate::output::{Output, print_json, success};

#[derive(Args)]
pub struct AnnotationsArgs {
    id: BookId,
    /// Markdown (default, unless printing with --json) or JSON.
    #[arg(long, value_enum)]
    format: Option<FormatArg>,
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

pub fn run(lib: &Library, args: &AnnotationsArgs, output: Output) -> Result<()> {
    // --json is about what's printed, so it leaves a file's format alone.
    let format = match (args.format, &args.out) {
        (Some(FormatArg::Markdown), None) if output.is_json() => {
            bail!("--json prints JSON; drop --format markdown, or add --out to save Markdown")
        }
        (Some(format), _) => format,
        (None, None) if output.is_json() => FormatArg::Json,
        (None, _) => FormatArg::Markdown,
    };
    let id = args.id;
    let book = lib.book(id)?;
    let items = lib.annotations(id)?;
    let own = lib.parallax_highlights(id)?;
    let text = Format::from(format).write(&book, &items, &own);
    match &args.out {
        Some(path) => {
            std::fs::write(path, text).with_context(|| path.display().to_string())?;
            if output.is_json() {
                return print_json(&serde_json::json!({
                    "path": path,
                    "annotations": items.len() + own.len(),
                }));
            }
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
