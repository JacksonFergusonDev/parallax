//! `parallax-cli goodreads …`: Goodreads exports and the books saved from them.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use parallax_core::goodreads::{self, MissingPick, Pick};
use parallax_core::goodreads_insights::{self, Insights};
use parallax_library::Library;

use crate::output::{Output, print_json, table};
use crate::paths::library_root;

#[derive(Clone, Copy, clap::ValueEnum)]
enum ConflictChoice {
    Mine,
    Goodreads,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum MissingChoice {
    Keep,
    Remove,
}

#[derive(Subcommand)]
pub enum GoodreadsCommand {
    /// Show shelf counts, or the books on one shelf, from an export file. Reads only.
    Show {
        file: PathBuf,
        /// List the books on this shelf (read, to-read, currently-reading or one of yours).
        #[arg(long)]
        shelf: Option<String>,
    },
    /// Save an export in the library. Importing a newer export updates the
    /// books saved before, matched by Goodreads Book Id, without duplicating
    /// them. Where you changed a book here and the export changed it too, and
    /// for books the export no longer has, it uses the recommended choices
    /// unless you say otherwise.
    Import(ImportArgs),
    /// Show the saved books, as shelf counts or the books on one shelf.
    Saved {
        #[arg(long)]
        shelf: Option<String>,
    },
    /// Reading insights from the saved books: books a year, ratings, the
    /// to-read pile, authors, series and more.
    Stats {
        /// Work them out from this export instead, without saving it. The
        /// library is only read for matches when `--library` is given.
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

#[derive(Args)]
pub struct ImportArgs {
    file: PathBuf,
    /// Only report what would change and what needs a decision.
    #[arg(long)]
    dry_run: bool,
    /// When you and the export both changed a book: keep yours (recommended) or use Goodreads'.
    #[arg(long, value_enum, default_value = "mine")]
    conflicts: ConflictChoice,
    /// For books the export no longer has: keep them (recommended) or remove them.
    #[arg(long, value_enum, default_value = "keep")]
    missing: MissingChoice,
}

pub fn run(library: Option<PathBuf>, command: GoodreadsCommand, output: Output) -> Result<()> {
    match command {
        GoodreadsCommand::Show { file, shelf } => show(&file, shelf.as_deref(), output),
        GoodreadsCommand::Import(args) => import(library, &args, output),
        GoodreadsCommand::Saved { shelf } => saved(library, shelf.as_deref(), output),
        GoodreadsCommand::Stats { file } => stats(library, file.as_deref(), output),
    }
}

fn show(file: &Path, shelf: Option<&str>, output: Output) -> Result<()> {
    let books =
        goodreads::read_file(file).with_context(|| format!("reading {}", file.display()))?;
    print_books(&books, shelf, output)
}

fn import(library: Option<PathBuf>, args: &ImportArgs, output: Output) -> Result<()> {
    let file = &args.file;
    let root = library_root(library)?;
    let mut lib = Library::open(&root)?;
    let books =
        goodreads::read_file(file).with_context(|| format!("reading {}", file.display()))?;
    if args.dry_run {
        let plan = goodreads::plan(&lib, &books)?;
        if output.is_json() {
            return print_json(&plan);
        }
        print_plan(&plan);
        return Ok(());
    }
    let conflicts = match args.conflicts {
        ConflictChoice::Mine => Pick::Mine,
        ConflictChoice::Goodreads => Pick::Goodreads,
    };
    let missing = match args.missing {
        MissingChoice::Keep => MissingPick::Keep,
        MissingChoice::Remove => MissingPick::Remove,
    };
    let report = goodreads::import_choosing(
        &mut lib,
        &books,
        &goodreads::ExportFile::of(file),
        conflicts,
        missing,
    )
    .with_context(|| format!("importing {}", file.display()))?;
    if output.is_json() {
        return print_json(&report);
    }
    println!(
        "{} added, {} updated, {} unchanged; {} kept and {} removed of the books no longer in the export; {} conflicts settled your way, {} Goodreads'{}",
        report.added,
        report.updated,
        report.unchanged,
        report.kept,
        report.removed,
        report.kept_yours,
        report.took_goodreads,
        if report.skipped > 0 {
            format!("; {} skipped (no Goodreads Book Id)", report.skipped)
        } else {
            String::new()
        }
    );
    Ok(())
}

/// What a dry run would change.
fn print_plan(plan: &goodreads::ImportPlan) {
    println!(
        "{} to add, {} to update, {} unchanged",
        plan.added, plan.updated, plan.unchanged
    );
    for c in &plan.conflicts {
        let changes: Vec<_> = c
            .changes
            .iter()
            .map(|f| format!("{}: yours {}, Goodreads {}", f.label, f.mine, f.theirs))
            .collect();
        println!("Changed in both: {} ({})", c.title, changes.join("; "));
    }
    for m in &plan.missing {
        println!("No longer in the export: {} ({})", m.title, m.status);
    }
}

fn saved(library: Option<PathBuf>, shelf: Option<&str>, output: Output) -> Result<()> {
    let root = library_root(library)?;
    let lib = Library::open(&root)?;
    let books = goodreads::saved(&lib)?;
    print_books(&books, shelf, output)
}

fn stats(library: Option<PathBuf>, file: Option<&Path>, output: Output) -> Result<()> {
    let today = goodreads_insights::today();
    let insights = if let Some(file) = file {
        let books =
            goodreads::read_file(file).with_context(|| format!("reading {}", file.display()))?;
        let library = if let Some(root) = library {
            Library::open(&root)?.books()?
        } else {
            Vec::new()
        };
        goodreads_insights::compute(&books, &library, today)
    } else {
        let root = library_root(library)?;
        goodreads_insights::insights(&Library::open(&root)?, today)?
    };
    if output.is_json() {
        print_json(&insights)?;
    } else {
        print_insights(&insights);
    }
    Ok(())
}

/// Shelf counts, or the books on one shelf.
fn print_books(books: &[goodreads::Book], shelf: Option<&str>, output: Output) -> Result<()> {
    let Some(shelf) = shelf else {
        let counts = goodreads::shelf_counts(books);
        if output.is_json() {
            return print_json(&counts);
        }
        let mut rows = table(&["Shelf", "Books"]);
        for (name, count) in counts {
            rows.add_row([name, count.to_string()]);
        }
        println!("{rows}");
        return Ok(());
    };
    let mut on_shelf: Vec<_> = books
        .iter()
        .filter(|b| b.shelves.iter().any(|s| s.name == shelf) || b.shelf.name() == shelf)
        .collect();
    if on_shelf.is_empty() {
        bail!("no books on a shelf called {shelf}");
    }
    on_shelf.sort_by_key(|b| {
        b.shelves
            .iter()
            .find(|s| s.name == shelf)
            .and_then(|s| s.position)
            .unwrap_or(u32::MAX)
    });
    if output.is_json() {
        return print_json(&on_shelf);
    }
    let mut rows = table(&["Title", "Author", "Series", "Rating", "Read"]);
    for b in on_shelf {
        rows.add_row([
            b.title.clone(),
            b.authors.first().cloned().unwrap_or_default(),
            b.series
                .as_ref()
                .map_or_default(|s| format!("{} #{}", s.name, s.number)),
            b.rating.map_or_default(|r| format!("{r}/5")),
            b.date_read
                .map_or_default(|d| d.format("%Y-%m-%d").to_string()),
        ]);
    }
    println!("{rows}");
    Ok(())
}

fn print_insights(i: &Insights) {
    let t = &i.totals;
    let title = |id: &str| {
        i.books
            .iter()
            .find(|b| b.book.goodreads_id == id)
            .map_or_else(|| id.to_owned(), |b| b.book.title.clone())
    };
    if let Some(import) = &i.import {
        println!(
            "From {}, imported {}",
            import.file_name.as_deref().unwrap_or("an export"),
            import.imported_at.format("%Y-%m-%d")
        );
    }
    println!(
        "{} books: {} read, {} to read, {} reading; {} pages read; {} in your library",
        t.books, t.read, t.to_read, t.reading, t.pages_read, t.in_library
    );
    if t.read_undated > 0 {
        println!("{} read books have no date read", t.read_undated);
    }
    let mut years = table(&["Year", "Books", "Pages"]);
    for y in &i.years {
        years.add_row([y.year.to_string(), y.books.to_string(), y.pages.to_string()]);
    }
    println!("{years}");
    if let Some(p) = &i.pace {
        println!(
            "{}: {} so far, against {} by this date last year ({} in all)",
            p.year, p.this_year, p.last_year_by_now, p.last_year
        );
    }
    let r = &i.ratings;
    println!(
        "Ratings 1-5: {:?}, {} unrated, average {}",
        r.stars,
        r.unrated,
        r.average
            .map_or_else(|| "none".into(), |a| format!("{a:.2}"))
    );
    let b = &i.to_read;
    println!(
        "To read: {} books ({} in your library), median {} days on the shelf{}",
        b.books,
        b.in_library,
        b.median_age_days.unwrap_or(0),
        b.years_to_clear
            .map_or_default(|y| format!(", {y:.1} years at your pace"))
    );
    if let Some(w) = &i.wait {
        println!(
            "Median wait before reading: {} days over {} books; longest {} days ({})",
            w.median_days,
            w.books,
            w.longest_days,
            title(&w.longest)
        );
    }
    if !i.authors.is_empty() {
        let mut authors = table(&["Author", "Read", "Books", "Your average"]);
        for a in &i.authors {
            authors.add_row([
                a.name.clone(),
                a.read.to_string(),
                a.books.to_string(),
                a.average.map_or_default(|v| format!("{v:.1}")),
            ]);
        }
        println!("{authors}");
    }
    if !i.series.is_empty() {
        let mut series = table(&["Series", "Read", "On your shelves", "Missing"]);
        for s in &i.series {
            series.add_row([
                s.name.clone(),
                s.read.join(", "),
                s.unread.join(", "),
                s.missing
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ]);
        }
        println!("{series}");
    }
}
