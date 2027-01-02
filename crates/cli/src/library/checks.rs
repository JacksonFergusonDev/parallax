//! Finding and repairing what's wrong with books in the library.

use anyhow::Result;
use parallax_core::duplicates::library_duplicates;
use parallax_core::health::check_library;
use parallax_core::{review, tune_up};
use parallax_library::{BookId, Library};

use super::ids_or_all;
use crate::output::{Output, print_json, reasons_label, table};

pub fn check(lib: &mut Library, output: Output) -> Result<()> {
    let findings = check_library(lib, |_, _| {})?;
    if output.is_json() {
        return print_json(&findings);
    }
    let mut rows = table(&["Check", "Book", "Detail"]);
    for f in &findings {
        let titles: Vec<String> = f
            .book_ids
            .iter()
            .filter_map(|&id| lib.book(id).ok().map(|b| b.title))
            .collect();
        let label = format!("{:?}", f.check);
        rows.add_row(vec![label, titles.join("; "), f.detail.clone()]);
    }
    println!("{rows}");
    println!("{} findings", findings.len());
    Ok(())
}

pub fn repair(lib: &mut Library, ids: Vec<BookId>, apply: bool, output: Output) -> Result<()> {
    for &id in &ids {
        lib.book(id)?;
    }
    let ids = ids_or_all(lib, ids)?;
    let found = tune_up::repairable(lib, &ids)?;
    if apply {
        let ids: Vec<BookId> = found.iter().map(|f| f.book_id).collect();
        tune_up::repair(lib, &ids)?;
    }
    if output.is_json() {
        return print_json(&found);
    }
    let mut rows = table(&["Book", "Cover pages", "Links corrected", "Links removed"]);
    for f in &found {
        rows.add_row(vec![
            lib.book(f.book_id)?.title,
            f.counts.covers.to_string(),
            f.counts.paths.to_string(),
            f.counts.unlinked.to_string(),
        ]);
    }
    println!("{rows}");
    if apply {
        println!("repaired {} books", found.len());
    } else {
        println!("(dry run; pass --apply to repair these books)");
    }
    Ok(())
}

pub fn review(lib: &mut Library, ids: &[BookId], output: Output) -> Result<()> {
    for &id in ids {
        lib.book(id)?;
    }
    let review = review::review(lib, ids)?;
    if output.is_json() {
        return print_json(&review);
    }
    let mut rows = table(&["Issue", "Book", "Detail"]);
    for f in &review.findings {
        let title = lib.book(f.book_id).map_or_default(|b| b.title);
        rows.add_row(vec![format!("{:?}", f.issue), title, f.detail.clone()]);
    }
    println!("{rows}");
    println!(
        "{} findings, {} duplicate groups",
        review.findings.len(),
        review.duplicates.len()
    );
    Ok(())
}

pub fn duplicates(lib: &mut Library, output: Output) -> Result<()> {
    let groups = library_duplicates(lib)?;
    if output.is_json() {
        return print_json(&groups);
    }
    for g in &groups {
        println!("{}", reasons_label(&g.reasons));
        for m in &g.members {
            let b = lib.book(m.book_id)?;
            println!(
                "  {} #{:<5} {} — {}",
                if m.remove { "remove?" } else { "keep   " },
                b.id,
                b.title,
                b.authors.join(", "),
            );
        }
    }
    println!("{} groups", groups.len());
    Ok(())
}
