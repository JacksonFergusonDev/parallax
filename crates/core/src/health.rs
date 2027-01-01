//! "Check library": problems worth fixing before books go to a reader, from
//! the Quality Check calibre plugin (kiwidude68), limited to checks that need
//! only the library and the EPUB files.

use std::collections::BTreeMap;
use std::sync::Mutex;

use std::path::Path;

use parallax_comic::{Cbz, SkipReason};
use parallax_epub::{Inspection, RepairCounts, inspect, repairs};
use parallax_library::{Book, BookFiles, CoverQuality, LibraryHandle};
use parallax_types::BookId;
use rayon::prelude::*;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Unreadable,
    Drm,
    MissingFiles,
    BrokenLinks,
    NoCover,
    SmallCover,
    NoAuthor,
    SeriesWithoutNumber,
    SeriesGap,
    Unmanifested,
    /// Left out of copies sent to devices automatically.
    Clutter,
    /// Not a problem; some readers want to know.
    EmbeddedFonts,
    /// Comic pages that aren't readable images.
    DamagedPages,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Finding {
    pub check: Check,
    pub book_ids: Vec<BookId>,
    pub detail: String,
    /// For broken links: what repairing the book would do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repairs: Option<RepairCounts>,
}

/// Books whose files are read before a held one can be removed.
const READ_AT_ONCE: usize = 32;

/// Reads these books' files with `read`, across the CPU's cores. The library is
/// only needed in between, and a few books are held at a time, so nobody waits
/// long to remove one. Books that have gone are left out.
pub(crate) fn read_files<T: Send>(
    library: &mut impl LibraryHandle,
    ids: &[BookId],
    read: impl Fn(&Book, &BookFiles) -> T + Sync,
) -> parallax_library::Result<Vec<(Book, T)>> {
    let mut out = Vec::with_capacity(ids.len());
    for ids in ids.chunks(READ_AT_ONCE) {
        let held = library.with(|library| {
            ids.iter()
                .filter_map(|&id| match library.book(id) {
                    Ok(book) => Some(Ok((book, library.book_files(id)))),
                    Err(parallax_library::Error::NotFound(_)) => None,
                    Err(error) => Some(Err(error)),
                })
                .collect::<parallax_library::Result<Vec<_>>>()
        })?;
        out.par_extend(held.into_par_iter().map(|(book, files)| {
            let found = read(&book, &files);
            (book, found)
        }));
    }
    Ok(out)
}

/// Runs every check. Book files are read across the CPU's cores;
/// `on_progress(done, total)` follows each one, in the order they finish.
/// Findings come out in the same order however the reads were scheduled.
pub fn check_library(
    library: &mut impl LibraryHandle,
    on_progress: impl FnMut(usize, usize) + Send,
) -> parallax_library::Result<Vec<Finding>> {
    let ids: Vec<BookId> = library
        .with(|library| library.books())?
        .iter()
        .map(|book| book.id)
        .collect();
    let (books, mut out) = check_books(library, &ids, on_progress)?;
    out.extend(series_gaps(&books));
    out.sort_by_key(|f| f.check);
    Ok(out)
}

/// The checks on each of these books, leaving out those that compare books.
/// Also returns the books, without any that have gone.
pub fn check_books(
    library: &mut impl LibraryHandle,
    ids: &[BookId],
    on_progress: impl FnMut(usize, usize) + Send,
) -> parallax_library::Result<(Vec<Book>, Vec<Finding>)> {
    let progress = Mutex::new((0, on_progress));
    let reads = read_files(library, ids, |_, file| {
        let read = read_file(file);
        let mut progress = progress
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        progress.0 += 1;
        let done = progress.0;
        (progress.1)(done, ids.len());
        read
    })?;
    let mut out = Vec::new();
    let books = reads
        .into_iter()
        .map(|(book, read)| {
            book_findings(&book, read, &mut out);
            book
        })
        .collect();
    Ok((books, out))
}

fn read_file(file: &BookFiles) -> FileRead {
    if is_comic(&file.book) {
        return comic_read(&file.book, file.cover_size());
    }
    let inspection = inspect(&file.book).map_err(|e| e.to_string());
    let broken = inspection
        .as_ref()
        .is_ok_and(|found| !found.broken_links.is_empty());
    let (repairs, remaining_links) = broken
        .then(|| repairs(&file.book).ok())
        .flatten()
        .map_or_else(
            || (RepairCounts::default(), Vec::new()),
            |r| (r.counts, r.remaining),
        );
    FileRead {
        repairs,
        remaining_links,
        inspection,
        cover_size: file.cover_size(),
        damaged_pages: Vec::new(),
    }
}

/// What the checks need from a book's files.
struct FileRead {
    inspection: Result<Inspection, String>,
    cover_size: Option<(u32, u32)>,
    /// Comic pages whose size can't be read from their headers.
    damaged_pages: Vec<String>,
    /// What can be done about broken links, if there are any.
    repairs: RepairCounts,
    /// Distinct broken targets that can't be repaired.
    remaining_links: Vec<String>,
}

fn is_comic(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "cbz")
}

/// A comic's checks in the EPUB checks' terms: hidden files are clutter and
/// other files that aren't pages are extra files.
fn comic_read(path: &Path, cover_size: Option<(u32, u32)>) -> FileRead {
    let mut read = FileRead {
        inspection: Err(String::new()),
        cover_size,
        damaged_pages: Vec::new(),
        repairs: RepairCounts::default(),
        remaining_links: Vec::new(),
    };
    let mut comic = match Cbz::open(path) {
        Ok(c) => c,
        Err(e) => {
            read.inspection = Err(e.to_string());
            return read;
        }
    };
    let mut inspection = Inspection::default();
    for skipped in comic.skipped() {
        match skipped.reason {
            SkipReason::Hidden => inspection.clutter.push(skipped.name.clone()),
            _ => inspection.unmanifested.push(skipped.name.clone()),
        }
    }
    for i in 0..comic.pages().len() {
        if !matches!(comic.page_dimensions(i), Ok(Some(_))) {
            read.damaged_pages.push(comic.pages()[i].name.clone());
        }
    }
    read.inspection = Ok(inspection);
    read
}

fn book_findings(book: &Book, read: FileRead, out: &mut Vec<Finding>) {
    let one = |check, detail: String| Finding {
        check,
        book_ids: vec![book.id],
        detail,
        repairs: None,
    };
    match read.inspection {
        Err(e) => out.push(one(Check::Unreadable, e)),
        Ok(found) => {
            let list = |v: &[String]| {
                let shown: Vec<&str> = v.iter().take(3).map(String::as_str).collect();
                let more = v.len().saturating_sub(3);
                if more > 0 {
                    format!("{} and {more} more", shown.join(", "))
                } else {
                    shown.join(", ")
                }
            };
            if found.drm {
                out.push(one(Check::Drm, "protected by DRM".into()));
            }
            if !found.missing_files.is_empty() {
                out.push(one(Check::MissingFiles, list(&found.missing_files)));
            }
            // Once a book is repaired, only what can't be put right is left.
            let repairs = if book.repaired {
                RepairCounts {
                    remaining: read.repairs.remaining,
                    ..RepairCounts::default()
                }
            } else {
                read.repairs
            };
            if !found.broken_links.is_empty() && (!book.repaired || repairs.remaining > 0) {
                let detail = if book.repaired {
                    list(&read.remaining_links)
                } else {
                    let mut links: Vec<String> = Vec::new();
                    for (_, target) in &found.broken_links {
                        if !links.contains(target) {
                            links.push(target.clone());
                        }
                    }
                    list(&links)
                };
                out.push(Finding {
                    repairs: (repairs.fixable() + repairs.remaining > 0).then_some(repairs),
                    ..one(Check::BrokenLinks, detail)
                });
            }
            if !found.unmanifested.is_empty() {
                out.push(one(Check::Unmanifested, list(&found.unmanifested)));
            }
            if !found.clutter.is_empty() {
                out.push(one(Check::Clutter, list(&found.clutter)));
            }
            if !found.fonts.is_empty() {
                out.push(one(Check::EmbeddedFonts, list(&found.fonts)));
            }
            if !read.damaged_pages.is_empty() {
                out.push(one(Check::DamagedPages, list(&read.damaged_pages)));
            }
        }
    }
    match read.cover_size {
        None => out.push(one(Check::NoCover, String::new())),
        Some((w, h)) if CoverQuality::of_height(h) == CoverQuality::Low => {
            out.push(one(Check::SmallCover, format!("{w}×{h}")));
        }
        Some(_) => {}
    }
    if book.authors.is_empty()
        || book
            .authors
            .iter()
            .all(|a| a.trim().eq_ignore_ascii_case("unknown"))
    {
        out.push(one(Check::NoAuthor, String::new()));
    }
    if book.series.is_some() && book.series_index.is_none() {
        out.push(one(
            Check::SeriesWithoutNumber,
            book.series.clone().unwrap_or_default(),
        ));
    }
}

/// Whole-numbered series with numbers missing between the first and last
/// one the library has ("Discworld: #3 missing").
pub fn series_gaps(books: &[Book]) -> Vec<Finding> {
    let mut series: BTreeMap<String, (String, Vec<(u32, BookId)>)> = BTreeMap::new();
    for b in books {
        let (Some(name), Some(index)) = (&b.series, &b.series_index) else {
            continue;
        };
        let Ok(n) = index.trim().parse::<f64>() else {
            continue;
        };
        if n.fract() != 0.0 || !(1.0..=10_000.0).contains(&n) {
            continue;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number in 1..=10000"
        )]
        series
            .entry(name.to_lowercase())
            .or_insert_with(|| (name.clone(), Vec::new()))
            .1
            .push((n as u32, b.id));
    }
    series
        .into_values()
        .filter_map(|(name, mut members)| {
            members.sort_unstable();
            let have: Vec<u32> = members.iter().map(|m| m.0).collect();
            let (first, last) = (*have.first()?, *have.last()?);
            let missing: Vec<String> = (first..=last)
                .filter(|n| !have.contains(n))
                .map(|n| format!("#{n}"))
                .collect();
            (!missing.is_empty()).then(|| Finding {
                check: Check::SeriesGap,
                book_ids: members.iter().map(|m| m.1).collect(),
                detail: format!("{name}: {} missing", missing.join(", ")),
                repairs: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(id: BookId, series: &str, index: &str) -> Book {
        Book {
            id,
            title: format!("B{id}"),
            authors: vec!["A".into()],
            contributors: None,
            series: Some(series.into()),
            series_index: Some(index.into()),
            tags: vec![],
            language: None,
            publisher: None,
            published: None,
            description: None,
            metadata_origins: parallax_library::MetadataOrigins::new(),
            identifiers: vec![],
            words: None,
            pages: None,
            pages_estimated: true,
            original_name: "b.epub".into(),
            file_size: 1,
            format: parallax_library::Format::Epub,
            kind: parallax_library::Kind::Book,
            direction: parallax_library::Direction::Ltr,
            has_cover: true,
            custom_cover: false,
            cover_upscaled: false,
            repaired: false,
            added_at: String::new(),
            modified_at: String::new(),
        }
    }

    #[test]
    fn finds_gaps_in_whole_numbered_series() {
        let books = [
            book(BookId::new(1), "Discworld", "1"),
            book(BookId::new(2), "discworld", "4.0"),
            book(BookId::new(3), "Discworld", "2"),
            book(BookId::new(4), "Novellas", "1.5"),
            book(BookId::new(5), "Novellas", "3"),
            book(BookId::new(6), "Complete", "1"),
            book(BookId::new(7), "Complete", "2"),
        ];
        let gaps = series_gaps(&books);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].detail, "Discworld: #3 missing");
        assert_eq!(gaps[0].book_ids, [1, 3, 2].map(BookId::new));
    }
}
