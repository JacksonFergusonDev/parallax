//! `library rules …`: automatic grouping rules.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use parallax_core::kobo::rules;
use parallax_library::{Library, RuleDraft, RuleId, RuleKind};

use crate::kobo::find_kobo;
use crate::output::{Output, print_json, success, table, warning};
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
        id: RuleId,
    },
    Disable {
        id: RuleId,
    },
    Rm {
        id: RuleId,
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

pub fn run(lib: &mut Library, command: RulesCommand, output: Output) -> Result<()> {
    match command {
        RulesCommand::Ls => ls(lib, output),
        RulesCommand::Add { kind, min, prefix } => add(lib, &kind, min, prefix, output),
        RulesCommand::Enable { id } => set_enabled(lib, id, true, output),
        RulesCommand::Disable { id } => set_enabled(lib, id, false, output),
        RulesCommand::Rm { id } => rm(lib, id, output),
        RulesCommand::Preview { mount } => preview(lib, mount.as_deref(), output),
        RulesCommand::Apply { mount } => apply(lib, mount.as_deref(), output),
    }
}

fn ls(lib: &Library, output: Output) -> Result<()> {
    let rules = lib.rules()?;
    if output.is_json() {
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

fn add(lib: &Library, kind: &str, min: usize, prefix: String, output: Output) -> Result<()> {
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
    if output.is_json() {
        return print_json(&rule);
    }
    println!("added rule #{}", rule.id);
    Ok(())
}

fn set_enabled(lib: &Library, id: RuleId, enabled: bool, output: Output) -> Result<()> {
    let rule = lib
        .rules()?
        .into_iter()
        .find(|r| r.id == id)
        .context("no such rule")?;
    let rule = lib.save_rule(
        Some(id),
        &RuleDraft {
            kind: rule.kind,
            enabled,
            min_books: rule.min_books,
            prefix: rule.prefix,
        },
    )?;
    if output.is_json() {
        return print_json(&rule);
    }
    Ok(())
}

fn rm(lib: &Library, id: RuleId, output: Output) -> Result<()> {
    lib.delete_rule(id)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "id": id }));
    }
    Ok(())
}

fn preview(lib: &mut Library, mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let planned = rules::plan(&lib.rules()?, lib, &kobo)?;
    if output.is_json() {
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

fn apply(lib: &mut Library, mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let added = rules::run(lib, &kobo, &backup_root()?, rules::Trigger::User)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "added": added }));
    }
    println!("added {added} books to collections");
    Ok(())
}
