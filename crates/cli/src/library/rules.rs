//! `library rules …`: automatic grouping rules.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use parallax_core::kobo::rules;
use parallax_library::{Library, RuleDraft, RuleKind};

use crate::kobo::find_kobo;
use crate::output::{print_json, success, table, warning};
use crate::paths::backup_root;

#[derive(Subcommand)]
pub enum RulesCommand {
    Ls,
    /// Add a rule: `series`, `tag`, `author` or `genre`. A genre rule uses
    /// tags that are genres, or the genre folder a book is in on the Kobo.
    Add {
        kind: String,
        /// Only make a collection once this many books share the value.
        #[arg(long, default_value_t = 2)]
        min: usize,
        /// Prepended to collection names, e.g. "Series: ".
        #[arg(long, default_value = "")]
        prefix: String,
    },
    Enable {
        id: i64,
    },
    Disable {
        id: i64,
    },
    Rm {
        id: i64,
    },
    /// Show what enabled rules would add on the connected Kobo (read-only).
    Preview {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
    /// Apply enabled rules on the connected Kobo. Writes, with a backup.
    Apply {
        #[arg(long)]
        mount: Option<PathBuf>,
    },
}

pub fn run(lib: &mut Library, command: RulesCommand, json: bool) -> Result<()> {
    match command {
        RulesCommand::Ls => ls(lib, json),
        RulesCommand::Add { kind, min, prefix } => add(lib, &kind, min, prefix),
        RulesCommand::Enable { id } => set_enabled(lib, id, true),
        RulesCommand::Disable { id } => set_enabled(lib, id, false),
        RulesCommand::Rm { id } => Ok(lib.delete_rule(id)?),
        RulesCommand::Preview { mount } => preview(lib, mount.as_deref(), json),
        RulesCommand::Apply { mount } => apply(lib, mount.as_deref()),
    }
}

fn ls(lib: &Library, json: bool) -> Result<()> {
    let rules = lib.rules()?;
    if json {
        return print_json(&rules);
    }
    if rules.is_empty() {
        println!("No rules.");
    }
    if !rules.is_empty() {
        let mut rows = table(&["ID", "Kind", "Minimum books", "Prefix", "Status"]);
        for r in rules {
            rows.add_row([
                r.id.to_string(),
                r.kind.to_string(),
                r.min_books.to_string(),
                r.prefix,
                if r.enabled {
                    success("enabled")
                } else {
                    warning("disabled")
                },
            ]);
        }
        println!("{rows}");
    }
    Ok(())
}

fn add(lib: &Library, kind: &str, min: usize, prefix: String) -> Result<()> {
    let Some(kind) = RuleKind::parse(kind) else {
        bail!("unknown rule kind {kind:?}; use series, tag, author or genre");
    };
    let rule = lib.save_rule(
        None,
        &RuleDraft {
            kind,
            enabled: true,
            min_books: min,
            prefix,
        },
    )?;
    println!("added rule #{}", rule.id);
    Ok(())
}

fn set_enabled(lib: &Library, id: i64, enabled: bool) -> Result<()> {
    let rule = lib
        .rules()?
        .into_iter()
        .find(|r| r.id == id)
        .context("no such rule")?;
    lib.save_rule(
        Some(id),
        &RuleDraft {
            kind: rule.kind,
            enabled,
            min_books: rule.min_books,
            prefix: rule.prefix,
        },
    )?;
    Ok(())
}

fn preview(lib: &mut Library, mount: Option<&Path>, json: bool) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let planned = rules::plan(&lib.rules()?, lib, &kobo)?;
    if json {
        return print_json(&planned);
    }
    if planned.is_empty() {
        println!("Nothing to do.");
    }
    for p in &planned {
        println!(
            "{} “{}”: add {} {}",
            if p.new { "create" } else { "update" },
            p.name,
            p.content_ids.len(),
            if p.content_ids.len() == 1 {
                "book"
            } else {
                "books"
            }
        );
    }
    Ok(())
}

fn apply(lib: &mut Library, mount: Option<&Path>) -> Result<()> {
    let kobo = find_kobo(mount)?;
    println!(
        "added {} books to collections",
        rules::run(lib, &kobo, &backup_root()?, rules::Trigger::User)?
    );
    Ok(())
}
