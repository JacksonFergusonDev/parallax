//! Backups of a Kobo's database: listing them and putting one back.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::find_kobo;
use crate::output::{Output, print_json};
use crate::paths::backup_root;

pub fn ls(mount: Option<&Path>, output: Output) -> Result<()> {
    let backups = find_kobo(mount)?.backups(&backup_root()?);
    if output.is_json() {
        return print_json(&backups);
    }
    for b in backups {
        let ops: Vec<String> = b.entries.iter().map(|e| e.op.to_string()).collect();
        let blocked = b.blocked.map(|why| format!(" (can't restore: {why})"));
        println!(
            "{}  before {}{}",
            b.file,
            if ops.is_empty() {
                "?".to_owned()
            } else {
                ops.join(", ")
            },
            blocked.unwrap_or_default()
        );
    }
    Ok(())
}

pub fn restore(backup: Option<PathBuf>, mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let root = backup_root()?;
    let backup = match backup {
        Some(b) => b,
        None => kobo
            .backups(&root)
            .first()
            .map(|b| PathBuf::from(&b.file))
            .context("no backups for this device")?,
    };
    let outcome = kobo.restore_backup(&root, &backup)?;
    if output.is_json() {
        return print_json(&outcome);
    }
    println!(
        "restored {}, with {} book files; the Kobo as it was is saved as {}",
        backup.display(),
        outcome.files_restored,
        outcome.safety_backup
    );
    Ok(())
}
