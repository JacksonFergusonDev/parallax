//! `library enhance`: missing metadata looked up online.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use parallax_core::enhance;
use parallax_device_kobo::KoboDevice;
use parallax_library::{BookId, Library};

use super::ids_or_all;
use crate::output::{Output, Reporter, print_json};

#[derive(Args)]
pub struct EnhanceArgs {
    /// Library book ids; all books if none.
    ids: Vec<BookId>,
    /// Also use the Kobo's series and folders.
    #[arg(long)]
    mount: Option<PathBuf>,
    #[arg(long)]
    apply: bool,
}

pub fn run(lib: &mut Library, args: EnhanceArgs, output: Output) -> Result<()> {
    let EnhanceArgs { ids, mount, apply } = args;
    let ids = ids_or_all(lib, ids)?;
    let clues = match mount {
        Some(m) => enhance::DeviceClues::read(lib, &KoboDevice::open(m)?)?,
        None => enhance::DeviceClues::default(),
    };
    let fetch = enhance::fetcher(lib).map_err(anyhow::Error::msg)?;
    let books = ids
        .iter()
        .map(|&id| lib.book(id))
        .collect::<parallax_library::Result<Vec<_>>>()?;
    let progress = Reporter::new(output);
    let proposals = enhance::propose(
        &books,
        &enhance::options(lib, &books),
        &fetch,
        &clues,
        |n, total, title| progress.update(n, total, title),
    );
    drop(progress);
    if output.is_json() {
        if apply {
            let accepted: Vec<_> = proposals
                .iter()
                .filter(|p| !p.is_empty() || !p.problems.is_empty())
                .map(enhance::Proposal::confident)
                .collect();
            enhance::apply(lib, &accepted)?;
        }
        return print_json(&proposals);
    }
    let mut accepted = Vec::new();
    for p in proposals
        .iter()
        .filter(|p| !p.is_empty() || !p.problems.is_empty())
    {
        println!("#{} {}", p.book_id, lib.book(p.book_id)?.title);
        print_proposal(p);
        accepted.push(p.confident());
    }
    let with = proposals.iter().filter(|p| !p.is_empty()).count();
    println!(
        "{with} of {} books have proposals (+ selected, ? low confidence)",
        proposals.len()
    );
    if apply {
        let updated = enhance::apply(lib, &accepted)?;
        println!("updated {} books", updated.len());
    } else {
        println!("(dry run; pass --apply to save the + changes)");
    }
    Ok(())
}

/// The sources of one finding, as a list.
fn names<T: ToString>(sources: &[T]) -> String {
    sources
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// What was found for one book, marking what --apply would save.
fn print_proposal(p: &enhance::Proposal) {
    let mark = |confident: bool| if confident { "+" } else { "?" };
    if let Some(a) = &p.authors {
        println!(
            "  {} authors {}  ({})",
            mark(a.confident),
            a.names.join(", "),
            names(&a.sources)
        );
    }
    if let Some(s) = &p.series {
        let index = s.index.as_deref().map_or_default(|i| format!(" #{i}"));
        println!(
            "  {} series  {}{index}  ({})",
            mark(s.confident),
            s.name,
            s.source
        );
    }
    for g in &p.genres {
        println!(
            "  {} genre   {}  ({})",
            mark(g.confident),
            g.name,
            names(&g.sources)
        );
    }
    if let Some(details) = &p.details {
        let detail_mark = mark(details.confident);
        let values = &details.values;
        if !values.contributors.is_empty() {
            println!(
                "  {detail_mark} contributors  {}",
                values
                    .contributors
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(publisher) = &values.publisher {
            println!("  {detail_mark} publisher  {publisher}");
        }
        if let Some(description) = &values.description {
            let label = if p.record.is_some() {
                "synopsis"
            } else {
                "description"
            };
            let source = details.source.map_or_default(|s| format!("  ({s})"));
            println!("  {detail_mark} {label}  {}{source}", preview(description));
        }
    }
    if let Some(record) = &p.record {
        println!("  Data: {} ({})", record.catalog.label(), record.url);
    }
    for issue in &p.issues {
        println!("  ? Metron candidate: {}", issue.title);
    }
    for problem in &p.problems {
        println!("  ! {problem}");
    }
}

/// The start of a description as plain text, for a line of output.
fn preview(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let text = words.join(" ");
    match text.char_indices().nth(100) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text,
    }
}
