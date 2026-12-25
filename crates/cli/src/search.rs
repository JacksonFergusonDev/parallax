//! `library search`: find passages inside every book.

use std::path::Path;

use anyhow::Result;
use clap::Args;
use console::style;
use parallax_search::{Options, Results, Search};

use crate::output::{Reporter, warning};
use crate::print_json;

#[derive(Args)]
pub struct SearchArgs {
    /// Words to find; put an exact phrase in quotes, inside the shell's own.
    #[arg(required = true)]
    query: Vec<String>,
    /// Only this book, listing its passages.
    #[arg(long)]
    book: Option<i64>,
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

pub fn run(root: &Path, args: &SearchArgs, json: bool) -> Result<()> {
    let search = Search::new(root);
    if !args.no_index {
        let progress = Reporter::new(json);
        search.sync(|done, total| {
            progress.update(done, total, "reading books");
            true
        })?;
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
    if json {
        return print_json(&results);
    }
    show(&results);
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
