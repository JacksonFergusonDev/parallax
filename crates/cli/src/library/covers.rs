//! Finding, replacing and upscaling covers.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Args;
use parallax_library::{BookId, Library};

use crate::output::{Output, print_json, table};

#[derive(Args)]
pub struct UpscaleArgs {
    id: BookId,
    out: PathBuf,
    /// Use the slower, more detailed model.
    #[arg(long)]
    detailed: bool,
    /// The folder holding the compiled Core ML models.
    #[arg(long, default_value = "app/src-tauri/models")]
    models: PathBuf,
}

#[derive(Args)]
pub struct CoverArgs {
    id: BookId,
    #[arg(long, conflicts_with_all = ["file", "reset"])]
    url: Option<String>,
    #[arg(long, conflicts_with = "reset")]
    file: Option<PathBuf>,
    /// Go back to the cover inside the EPUB.
    #[arg(long)]
    reset: bool,
}

pub fn search(lib: &Library, id: BookId, output: Output) -> Result<()> {
    let found = parallax_covers::search(&parallax_core::covers::query(&lib.book(id)?));
    if output.is_json() {
        return print_json(&found);
    }
    if !found.is_empty() {
        let mut rows = table(&["Source", "URL"]);
        for c in &found {
            rows.add_row([c.source, c.url.as_str()]);
        }
        println!("{rows}");
    }
    Ok(())
}

pub fn upscale(lib: &Library, args: &UpscaleArgs, output: Output) -> Result<()> {
    let UpscaleArgs {
        id,
        out,
        detailed,
        models,
    } = args;
    let source = lib
        .cover_source(*id)?
        .context("this book has no cover to upscale")?;
    let started = std::time::Instant::now();
    let model = if *detailed {
        parallax_upscale::Model::Detailed
    } else {
        parallax_upscale::Model::Fast
    };
    let engine = parallax_upscale::CoreMl::load(&models.join(model.file_name()), model)?;
    let up = parallax_upscale::upscale_cover(
        &engine,
        &source,
        parallax_library::CUSTOM_COVER_MAX_HEIGHT,
        |done, total| {
            if !output.is_json() {
                eprint!("\rtile {done} of {total}");
            }
        },
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    if !output.is_json() {
        eprintln!();
    }
    std::fs::write(out, &up.after_png)?;
    if output.is_json() {
        return print_json(&serde_json::json!({
            "path": out,
            "before": { "width": up.before_size.0, "height": up.before_size.1 },
            "after": { "width": up.after_size.0, "height": up.after_size.1 },
            "seconds": started.elapsed().as_secs_f32(),
        }));
    }
    println!(
        "{}×{} to {}×{} in {:.1}s: {}",
        up.before_size.0,
        up.before_size.1,
        up.after_size.0,
        up.after_size.1,
        started.elapsed().as_secs_f32(),
        out.display()
    );
    Ok(())
}

pub fn set(lib: &mut Library, args: CoverArgs, output: Output) -> Result<()> {
    let CoverArgs {
        id,
        url,
        file,
        reset,
    } = args;
    let book = if reset {
        lib.reset_cover(id)?
    } else if let Some(url) = url {
        lib.set_cover(id, &parallax_covers::download(&url)?)?
    } else if let Some(file) = file {
        lib.set_cover(id, &std::fs::read(file)?)?
    } else {
        bail!("pass --url, --file or --reset");
    };
    if output.is_json() {
        return print_json(&book);
    }
    println!("cover updated for #{} {}", book.id, book.title);
    Ok(())
}
