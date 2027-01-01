//! The points the library can go back to.

use anyhow::Result;
use parallax_library::Library;

use crate::output::{print_json, success};

pub fn ls(lib: &Library, json: bool) -> Result<()> {
    let snapshots = lib.snapshots();
    if json {
        return print_json(&snapshots);
    }
    for s in snapshots {
        let blocked = s.blocked.map(|why| format!(" (can't restore: {why})"));
        println!(
            "{}  before {} {}: {} books{}",
            s.file,
            s.op,
            s.detail.unwrap_or_default(),
            s.books,
            blocked.unwrap_or_default()
        );
    }
    Ok(())
}

pub fn restore(lib: &mut Library, file: &str, json: bool) -> Result<()> {
    let outcome = lib.restore_snapshot(file)?;
    if json {
        return print_json(&outcome);
    }
    println!(
        "{} {file}: {} books brought back, {} set aside; the library as it was is saved as {}",
        success("restored"),
        outcome.restored,
        outcome.set_aside,
        outcome.safety_snapshot
    );
    for title in outcome.lost {
        println!("files gone for good: {title}");
    }
    Ok(())
}
