//! `kobo stats`: reading statistics from a Kobo and KOReader.

use std::path::Path;

use anyhow::Result;
use parallax_core::kobo::stats::{KoReaderStats, reading_stats};

use super::{app_library, find_kobo};
use crate::output::{Output, print_json, table};

pub fn run(mount: Option<&Path>, output: Output) -> Result<()> {
    let kobo = find_kobo(mount)?;
    let mut library = app_library()?;
    let stats = reading_stats(&kobo, library.as_mut())?;
    if output.is_json() {
        return print_json(&stats);
    }
    let hours = |secs: u64| format!("{:.1} h", secs as f64 / 3600.0);
    println!(
        "{}: {} read across {} books on the device",
        stats.device_model,
        hours(stats.total_secs),
        stats.books_on_device
    );
    let mut by_year = std::collections::BTreeMap::<String, usize>::new();
    for b in &stats.finished {
        let year = b
            .finished_at
            .map_or_else(|| "undated".to_owned(), |d| d.format("%Y").to_string());
        *by_year.entry(year).or_default() += 1;
    }
    println!("{} books finished", stats.finished.len());
    for (year, n) in by_year.iter().rev() {
        println!("  {year}: {n}");
    }
    if !stats.reading.is_empty() {
        let mut rows = table(&["Reading", "Progress", "Time", "Left"]);
        for b in &stats.reading {
            rows.add_row([
                b.title.clone(),
                format!("{}%", b.percent),
                b.time_secs.map_or_default(hours),
                b.left_secs.map_or_default(hours),
            ]);
        }
        println!("{rows}");
    }
    match stats.koreader {
        Some(KoReaderStats::Available { total_secs, books }) => {
            println!(
                "KOReader: {} read across {} book{}",
                hours(total_secs),
                books.len(),
                if books.len() == 1 { "" } else { "s" }
            );
            if !books.is_empty() {
                let mut rows = table(&["KOReader book", "Authors", "Time"]);
                for book in books {
                    rows.add_row([
                        book.title,
                        book.authors.unwrap_or_default(),
                        hours(book.time_secs),
                    ]);
                }
                println!("{rows}");
            }
        }
        Some(KoReaderStats::Unavailable) => {
            eprintln!("Couldn’t read KOReader’s statistics database.");
        }
        None => {}
    }
    Ok(())
}
