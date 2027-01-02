//! `library search`: find passages inside every book. It's off until turned
//! on, as the index takes room on disk.

use anyhow::{Result, bail};
use clap::Args;
use console::style;
use parallax_library::{BookId, Library};
use parallax_search::{Info, Options, Results, SETTING, Search, Synced, setting_value};

use crate::output::{Output, Reporter, print_json, warning};

#[derive(Args)]
pub struct SearchArgs {
    /// Words to find; put an exact phrase in quotes, inside the shell's own.
    #[arg(required_unless_present_any = ["enable", "disable"])]
    query: Vec<String>,
    /// Turn searching inside books on for this library, and read its books.
    #[arg(long, conflicts_with_all = ["disable", "once"])]
    enable: bool,
    /// Turn it off and delete the index.
    #[arg(long, conflicts_with_all = ["once", "query"])]
    disable: bool,
    /// Search while it's off, reading the books into a temporary index that
    /// is deleted afterwards.
    #[arg(long, conflicts_with = "no_index")]
    once: bool,
    /// Only this book, listing its passages.
    #[arg(long)]
    book: Option<BookId>,
    /// Books to list.
    #[arg(long, default_value_t = 10)]
    limit: usize,
    /// Books to skip, or passages with --book.
    #[arg(long, default_value_t = 0)]
    offset: usize,
    /// Passages to show for each book.
    #[arg(long, default_value_t = 3)]
    passages: usize,
    /// Search what's indexed already, without reading new books first.
    #[arg(long)]
    no_index: bool,
}

pub fn run(library: &Library, args: &SearchArgs, output: Output) -> Result<()> {
    let root = library.root();
    let mut search = Search::new(root);
    if args.disable {
        library.set_setting(SETTING, setting_value(false))?;
        search.delete()?;
        return report(search.info()?, output);
    }
    if args.enable {
        library.set_setting(SETTING, setting_value(true))?;
    }
    // Kept until the results are read.
    let mut temporary = None;
    if args.once && !search.enabled()? {
        let dir = tempfile::tempdir()?;
        search = Search::temporary(root, dir.path());
        temporary = Some(dir);
    }
    if !search.enabled()? {
        bail!(
            "searching inside books is off for this library.\n\
             Turn it on with `parallax-cli library search --enable` (its index would take about {}),\n\
             or add --once to search this time without keeping an index.",
            megabytes(search.info()?.estimate_bytes)
        );
    }
    if !args.no_index {
        let progress = Reporter::new(output);
        let synced = search.sync(|done, total| {
            progress.update(done, total, "reading books");
            true
        })?;
        drop(progress);
        explain(synced);
    }
    if args.query.is_empty() {
        return report(search.info()?, output);
    }
    let results = search.search(
        &args.query.join(" "),
        &Options {
            book: args.book,
            offset: args.offset,
            limit: args.limit,
            passages: args.passages,
        },
    )?;
    drop(temporary);
    if output.is_json() {
        return print_json(&results);
    }
    show(&results);
    Ok(())
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

/// Why books may be missing, on stderr so `--json` stays clean.
fn explain(synced: Synced) {
    if synced.busy {
        eprintln!(
            "{}",
            warning("another process is indexing; results may be incomplete")
        );
    }
    if let Some(space) = synced.low_space {
        eprintln!(
            "{}",
            warning(&format!(
                "indexing stopped: {} free, and it needs {}",
                megabytes(space.free),
                megabytes(space.needed)
            ))
        );
    }
}

fn report(info: Info, output: Output) -> Result<()> {
    if output.is_json() {
        return print_json(&info);
    }
    if info.enabled {
        println!(
            "Searching inside books is on. The index takes {}.",
            megabytes(info.index_bytes)
        );
    } else {
        println!("Searching inside books is off. No index is kept.");
    }
    Ok(())
}

/// Book text goes to a terminal, so nothing in it may control one.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn show(results: &Results) {
    let pending = results.status.pending();
    if pending > 0 {
        println!(
            "{}",
            warning(&format!("{pending} books aren't indexed yet"))
        );
    }
    if results.status.failed > 0 {
        println!(
            "{}",
            warning(&format!("{} books couldn't be read", results.status.failed))
        );
    }
    if results.status.unavailable > 0 {
        println!(
            "{}",
            warning(&format!(
                "{} books' files are unavailable",
                results.status.unavailable
            ))
        );
    }
    if results.books.is_empty() {
        println!("no matches");
        return;
    }
    if results.relaxed {
        println!("Nothing has every word. These have some of them.");
    }
    for book in &results.books {
        println!(
            "\n{}  {}",
            style(format!("#{} {}", book.book_id, plain(&book.title))).bold(),
            plain(&book.authors.join(", "))
        );
        for passage in &book.passages {
            let snippet: String = passage
                .snippet
                .iter()
                .map(|part| {
                    if part.hit {
                        style(plain(&part.text)).yellow().bold().to_string()
                    } else {
                        plain(&part.text)
                    }
                })
                .collect();
            let chapter = passage.chapter.as_deref().map_or_default(plain);
            println!(
                "  {}",
                style(format!("{chapter} · {:.0}%", passage.fraction * 100.0)).dim()
            );
            println!("    {snippet}");
        }
        if book.matches > book.passages.len() {
            println!(
                "  {}",
                style(format!(
                    "{} matching passages (--book {})",
                    book.matches, book.book_id
                ))
                .dim()
            );
        }
    }
    println!(
        "\n{} books, {} passages",
        results.total_books, results.total_matches
    );
}
