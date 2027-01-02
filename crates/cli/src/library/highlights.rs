//! `library highlights`: every highlight and note, listed, searched or
//! exported.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use parallax_core::highlights::{Exported, Format, prepare, sources_label};
use parallax_library::{
    Book, BookId, Highlight, HighlightColor, HighlightFilter, HighlightSort, Library, Source,
    select_highlights,
};
use serde::Serialize;

use crate::output::{Output, print_json, success, warning};

#[derive(clap::Args)]
pub struct Args {
    /// Words that must all appear in the passage, note, title or author.
    search: Vec<String>,
    /// Only this library book.
    #[arg(long)]
    book: Option<BookId>,
    /// Only highlights made here.
    #[arg(long, value_enum)]
    source: Option<SourceArg>,
    /// Only highlights with a note.
    #[arg(long)]
    notes: bool,
    /// Only Parallax highlights of this colour.
    #[arg(long, value_enum)]
    color: Option<ColorArg>,
    #[arg(long, value_enum, default_value_t = SortArg::Newest)]
    sort: SortArg,
    /// Save to --out instead of listing. A file holds just what matches.
    /// `folder` writes a Markdown file for each book with a match, with all of
    /// that book's highlights, and never overwrites a file you've changed.
    #[arg(long, value_enum, requires = "out")]
    export: Option<FormatArg>,
    /// The folder or file to export to.
    #[arg(long, requires = "export")]
    out: Option<PathBuf>,
    /// Replace the file at --out if there is one.
    #[arg(long, requires = "export")]
    force: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ColorArg {
    Yellow,
    Green,
    Blue,
    Pink,
}

impl From<ColorArg> for HighlightColor {
    fn from(color: ColorArg) -> Self {
        match color {
            ColorArg::Yellow => Self::Yellow,
            ColorArg::Green => Self::Green,
            ColorArg::Blue => Self::Blue,
            ColorArg::Pink => Self::Pink,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SourceArg {
    Kobo,
    Kindle,
    Parallax,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SortArg {
    Newest,
    Book,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FormatArg {
    Folder,
    Markdown,
    Json,
    Csv,
}

#[derive(Serialize)]
struct Listed<'a> {
    title: &'a str,
    authors: &'a [String],
    #[serde(flatten)]
    highlight: &'a Highlight,
}

pub fn run(library: &Library, args: Args, output: Output) -> Result<()> {
    let books = library.books()?;
    let filter = HighlightFilter {
        search: (!args.search.is_empty()).then(|| args.search.join(" ")),
        book_id: args
            .book
            .map(|id| library.book(id).map(|b| b.id))
            .transpose()?,
        source: args.source.map(|s| match s {
            SourceArg::Kobo => Source::Kobo,
            SourceArg::Kindle => Source::Kindle,
            SourceArg::Parallax => Source::Parallax,
        }),
        has_note: args.notes,
        color: args.color.map(Into::into),
    };
    let sort = match args.sort {
        SortArg::Newest => HighlightSort::Newest,
        SortArg::Book => HighlightSort::Book,
    };
    let items = select_highlights(&books, library.highlights()?, &filter, sort);

    if let (Some(format), Some(out)) = (args.export, args.out) {
        let format = match format {
            FormatArg::Folder => Format::Folder,
            FormatArg::Markdown => Format::Markdown,
            FormatArg::Json => Format::Json,
            FormatArg::Csv => Format::Csv,
        };
        if !items.is_empty() && format != Format::Folder && !args.force && out.exists() {
            bail!(
                "{} already exists; use --force to replace it",
                out.display()
            );
        }
        let done = prepare(library, items, format)
            .and_then(|job| job.write(&out))
            .with_context(|| format!("couldn't export to {}", out.display()))?;
        if output.is_json() {
            return print_json(&done);
        }
        print_exported(&done, &out);
        return Ok(());
    }

    let books: HashMap<BookId, &Book> = books.iter().map(|b| (b.id, b)).collect();
    let listed: Vec<Listed> = items
        .iter()
        .filter_map(|highlight| {
            let book = books.get(&highlight.book_id)?;
            Some(Listed {
                title: &book.title,
                authors: &book.authors,
                highlight,
            })
        })
        .collect();
    if output.is_json() {
        return print_json(&listed);
    }
    for item in &listed {
        let h = item.highlight;
        let mut about = vec![item.title.to_owned()];
        about.extend(h.chapter.clone());
        about.push(sources_label(&h.sources));
        about.extend(
            h.date()
                .and_then(|d| d.as_str().get(..10))
                .map(str::to_owned),
        );
        println!("{}", about.join(" · "));
        for line in h.text.iter().flat_map(|t| t.lines()) {
            println!("  > {line}");
        }
        for line in h.note.iter().flat_map(|n| n.lines()) {
            println!("  {line}");
        }
        println!();
    }
    println!("{}", count(listed.len(), "highlight"));
    Ok(())
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn print_exported(done: &Exported, out: &std::path::Path) {
    if done.highlights == 0 {
        println!("No highlights found, so nothing was written");
        return;
    }
    println!(
        "{} {} from {} to {}",
        success("saved"),
        count(done.highlights, "highlight"),
        count(done.books, "book"),
        out.display()
    );
    let Some(folder) = &done.folder else { return };
    println!(
        "{} new, {} updated, {} already up to date",
        folder.created.len(),
        folder.updated.len(),
        folder.unchanged.len()
    );
    for kept in &folder.kept {
        println!(
            "{} left {} as it is; wrote {}",
            warning("kept"),
            kept.file,
            kept.written_as
        );
    }
}
