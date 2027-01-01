//! `library annotations`: one book's highlights and notes.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Args;
use parallax_library::Library;

use crate::output::{print_json, success};

#[derive(Args)]
pub struct AnnotationsArgs {
    id: i64,
    /// Markdown (default, unless printing with --json) or JSON.
    #[arg(long, value_enum)]
    format: Option<AnnotationFormat>,
    /// Write to this file instead of printing.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum AnnotationFormat {
    Markdown,
    Json,
}

pub fn run(lib: &Library, args: &AnnotationsArgs, json: bool) -> Result<()> {
    // --json is about what's printed, so it leaves a file's format alone.
    let format = match (args.format, &args.out) {
        (Some(AnnotationFormat::Markdown), None) if json => {
            bail!("--json prints JSON; drop --format markdown, or add --out to save Markdown")
        }
        (Some(format), _) => format,
        (None, None) if json => AnnotationFormat::Json,
        (None, _) => AnnotationFormat::Markdown,
    };
    let id = args.id;
    let book = lib.book(id)?;
    let items = lib.annotations(id)?;
    let own = lib.parallax_highlights(id)?;
    let text = match format {
        AnnotationFormat::Markdown => parallax_core::annotations::markdown(&book, &items, &own),
        AnnotationFormat::Json => parallax_core::annotations::json(&book, &items, &own),
    };
    match &args.out {
        Some(path) => {
            std::fs::write(path, text).with_context(|| path.display().to_string())?;
            if json {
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
