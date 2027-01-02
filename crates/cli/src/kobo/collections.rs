//! Collections on a Kobo, and folders turned into them.

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Subcommand;
use parallax_core::kobo::collections::{self, CollectionChange, folder_groups};
use parallax_core::kobo::upkeep::merge_collections;

use super::{Source, content_ids, find_kobo};
use crate::output::{Output, print_json, success, table};
use crate::paths::backup_root;

#[derive(Subcommand)]
pub enum CollectionCommand {
    Create {
        name: String,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    Rename {
        from: String,
        to: String,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Delete collections (all in one backed-up session). Books stay.
    Delete {
        #[arg(required = true)]
        names: Vec<String>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Add books (device paths or ContentIDs) to a collection, creating it if needed.
    Add {
        name: String,
        #[arg(required = true)]
        books: Vec<String>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    Remove {
        name: String,
        #[arg(required = true)]
        books: Vec<String>,
        #[arg(long)]
        mount: Option<PathBuf>,
    },
}

pub fn ls(source: &Source, output: Output) -> Result<()> {
    let collections = source.open()?.collections()?;
    if output.is_json() {
        return print_json(&collections);
    }
    if collections.is_empty() {
        println!("No collections.");
    }
    if !collections.is_empty() {
        let mut rows = table(&["Collection", "Books"]);
        for c in collections {
            rows.add_row([c.name, c.book_count.to_string()]);
        }
        println!("{rows}");
    }
    Ok(())
}

pub fn change(command: CollectionCommand, output: Output) -> Result<()> {
    let (mount, changes) = match command {
        CollectionCommand::Create { name, mount } => {
            (mount, vec![CollectionChange::Create { name }])
        }
        CollectionCommand::Rename { from, to, mount } => {
            (mount, vec![CollectionChange::Rename { from, to }])
        }
        CollectionCommand::Delete { names, mount } => (
            mount,
            names
                .into_iter()
                .map(|name| CollectionChange::Delete { name })
                .collect(),
        ),
        CollectionCommand::Add { name, books, mount } => (
            mount,
            vec![CollectionChange::Add {
                name,
                content_ids: content_ids(&books),
            }],
        ),
        CollectionCommand::Remove { name, books, mount } => (
            mount,
            vec![CollectionChange::Remove {
                name,
                content_ids: content_ids(&books),
            }],
        ),
    };
    let kobo = find_kobo(mount.as_deref())?;
    collections::apply(&kobo, &backup_root()?, &changes)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "changes": changes }));
    }
    println!("{}", success("done"));
    Ok(())
}

pub fn folders(apply: bool, mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let groups = folder_groups(&kobo.open_db()?.books()?);
    if !output.is_json() {
        for g in &groups {
            println!("{:<30} {:>4} books", g.folder, g.content_ids.len());
        }
    }
    let applied = apply && !groups.is_empty();
    if applied {
        let changes: Vec<CollectionChange> = groups
            .iter()
            .map(|g| CollectionChange::Add {
                name: g.folder.clone(),
                content_ids: g.content_ids.clone(),
            })
            .collect();
        collections::apply(&kobo, &backup_root()?, &changes)?;
    }
    if output.is_json() {
        return print_json(&serde_json::json!({ "folders": groups, "applied": applied }));
    }
    if applied {
        println!("created {} collections", groups.len());
    } else if !apply {
        println!("(dry run; pass --apply to create these collections)");
    }
    Ok(())
}

pub fn merge(mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let removed = merge_collections(&kobo, &backup_root()?)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "removed": removed }));
    }
    println!("removed {removed} duplicate collection copies");
    Ok(())
}
