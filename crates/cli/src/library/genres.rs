//! `library genres`: standard genre names for tags and Kobo collections.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use parallax_core::kobo::genres;
use parallax_library::Library;

use crate::kobo::find_kobo;
use crate::output::{Output, print_json, success};
use crate::paths::backup_root;

#[derive(Args)]
pub struct GenresArgs {
    #[arg(long)]
    mount: Option<PathBuf>,
    /// Leave the Kobo out even if one is connected.
    #[arg(long)]
    library_only: bool,
    /// Also rename tags that only mention a genre ("Space Opera").
    #[arg(long)]
    loose: bool,
    #[arg(long)]
    apply: bool,
}

pub fn run(lib: &mut Library, args: &GenresArgs, output: Output) -> Result<()> {
    let GenresArgs {
        ref mount,
        library_only,
        loose,
        apply,
    } = *args;
    let kobo = if library_only {
        None
    } else if mount.is_some() {
        Some(find_kobo(mount.as_deref())?)
    } else {
        find_kobo(None).ok()
    };
    let plan = genres::plan(lib, kobo.as_ref()).map_err(anyhow::Error::msg)?;
    if output.is_json() && !apply {
        return print_json(&plan);
    }
    let tags: Vec<_> = plan.tags.iter().filter(|t| t.exact || loose).collect();
    // --apply --json prints only what was changed.
    for t in plan.tags.iter().filter(|_| !output.is_json()) {
        let chosen = t.exact || loose;
        println!(
            "{} tag “{}” → “{}” ({} {}){}",
            if chosen { "rename" } else { "  skip" },
            t.from,
            t.to,
            t.book_ids.len(),
            if t.book_ids.len() == 1 {
                "book"
            } else {
                "books"
            },
            if t.exact {
                ""
            } else {
                ", only mentions it: --loose"
            }
        );
    }
    for c in plan.collections.iter().filter(|_| !output.is_json()) {
        println!(
            "{} Kobo collection “{}” → “{}” ({} books)",
            if c.merge { " merge" } else { "rename" },
            c.from,
            c.to,
            c.books
        );
    }
    if tags.is_empty() && plan.collections.is_empty() {
        if output.is_json() {
            return print_json(&genres::TidyResult::default());
        }
        println!("Genres already use standard names.");
        return Ok(());
    }
    if !apply {
        println!("Run with --apply to make these changes.");
        return Ok(());
    }
    let choice = genres::TidyChoice {
        tags: tags
            .iter()
            .map(|t| (t.from.clone(), t.to.clone()))
            .collect(),
        collections: plan
            .collections
            .iter()
            .map(|c| (c.from.clone(), c.to.clone()))
            .collect(),
    };
    let result = genres::apply_tidy(lib, kobo.as_ref(), &backup_root()?, &choice)
        .map_err(anyhow::Error::msg)?;
    if output.is_json() {
        return print_json(&result);
    }
    println!(
        "{} {} books retagged, {} Kobo collections renamed or merged",
        success("done"),
        result.books,
        result.collections
    );
    Ok(())
}
