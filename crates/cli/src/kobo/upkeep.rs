//! A Kobo's health: problems and clutter, what Parallax did to it, its
//! software, and a report about it.

use std::path::Path;

use anyhow::{Context, Result};
use parallax_core::kobo::upkeep::{self, History};
use parallax_device_kobo::{onboard_path, remove_orphaned_images, tidy_apple_double};

use super::find_kobo;
use crate::output::{Output, print_json, success, warning};

pub fn tidy(mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let removed = tidy_apple_double(&kobo);
    if output.is_json() {
        return print_json(&serde_json::json!({ "removed": removed }));
    }
    println!("removed {removed} macOS ._ files");
    Ok(())
}

pub fn check(mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let h = upkeep::health(&kobo)?;
    if output.is_json() {
        return print_json(&h);
    }
    // Green when there's nothing to do, yellow when there is.
    let count = |n: usize, what: &str| {
        let text = format!("{n} {what}");
        if n == 0 {
            success(&text)
        } else {
            warning(&text)
        }
    };
    println!(
        "{}",
        count(h.missing_files.len(), "entries whose file is gone")
    );
    for m in &h.missing_files {
        println!("  {}  ({})", m.title, m.path);
    }
    println!(
        "{}",
        count(h.not_imported.len(), "files not in the Kobo's library")
    );
    for m in &h.not_imported {
        println!("  {}", m.path);
    }
    println!(
        "{}",
        count(h.duplicate_collections.len(), "duplicated collections")
    );
    for d in &h.duplicate_collections {
        println!("  {} ×{}", d.name, d.copies);
    }
    println!(
        "{} ({} KB)",
        count(h.orphaned_images, "leftover cover images"),
        h.orphaned_image_bytes / 1024
    );
    Ok(())
}

pub fn clean_images(mount: Option<&Path>, output: Output) -> Result<()> {
    let (files, bytes) = remove_orphaned_images(&find_kobo(mount)?)?;
    if output.is_json() {
        return print_json(&serde_json::json!({ "files": files, "bytes": bytes }));
    }
    println!(
        "removed {files} leftover cover images ({} KB)",
        bytes / 1024
    );
    Ok(())
}

pub fn history(mount: Option<&Path>, limit: usize, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let History {
        state,
        changed,
        missing,
    } = upkeep::history(&kobo, limit);
    if output.is_json() {
        return print_json(&state);
    }
    match &state.device {
        Some(d) => {
            println!("Parallax device id   {}", d.device_id);
            println!(
                "first write     {} (Parallax {}, firmware {})",
                d.first_write.at, d.first_write.parallax_version, d.first_write.firmware
            );
            println!(
                "latest write    {} (Parallax {}, firmware {})",
                d.last_write.at, d.last_write.parallax_version, d.last_write.firmware
            );
        }
        None => println!("Parallax has not changed this Kobo yet."),
    }
    println!(
        "books           {} written by Parallax ({} changed since, {} gone)",
        state.books.len(),
        changed.len(),
        missing.len()
    );
    for problem in &state.problems {
        println!("problem         {problem}");
    }
    for e in &state.log {
        let what = e.detail.clone().unwrap_or_else(|| {
            e.content_ids
                .iter()
                .map(|id| onboard_path(id).map_or_else(|| id.to_string(), |path| path.to_string()))
                .collect::<Vec<_>>()
                .join(", ")
        });
        let failed = e
            .error
            .as_deref()
            .map_or_default(|err| format!("  FAILED: {err}"));
        println!("{}  {:<10} {what}{failed}", e.at, e.op);
    }
    Ok(())
}

pub fn firmware(mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let update =
        parallax_core::kobo::firmware::check_online(kobo.version()).map_err(anyhow::Error::msg)?;
    if output.is_json() {
        return print_json(&update);
    }
    match update {
        Some(u) => println!(
            "Kobo software {} is available (this Kobo has {}). Connect your Kobo to Wi-Fi and sync to install it.{}",
            u.available,
            u.current,
            if u.beyond_support {
                " Parallax hasn't been tested with it yet, so it won't change this Kobo after the update."
            } else {
                ""
            }
        ),
        None => println!(
            "This Kobo has the latest software, {}.",
            kobo.version().firmware
        ),
    }
    Ok(())
}

pub fn report(mount: Option<&Path>, out: Option<&Path>, output: Output) -> Result<()> {
    let report = find_kobo(mount)?.report();
    let text = serde_json::to_string_pretty(&report)?;
    match out {
        Some(path) => {
            std::fs::write(path, text + "\n")
                .with_context(|| format!("could not write {}", path.display()))?;
            if output.is_json() {
                return print_json(&serde_json::json!({ "path": path }));
            }
            eprintln!(
                "{}",
                success(&format!(
                    "Saved the report for this {} to {}",
                    report.model_name,
                    path.display()
                ))
            );
        }
        None => println!("{text}"),
    }
    Ok(())
}
