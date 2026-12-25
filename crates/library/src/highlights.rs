//! Every highlight and note in one place: what was copied from Kobos and
//! Kindles (`annotations`) and what was made in the in-app reader
//! (`reader_highlights`), as one model.
//!
//! Bookmarks (a marked page with no words of yours or the book's) aren't
//! highlights, so they're left out. That includes a comic's page bookmarks,
//! unless you wrote a note on one.
//!
//! The same passage can be held twice: highlighted on two devices, or on a
//! device and again in Parallax. Those copies are shown as one entry only when
//! nothing can be lost by it (see [`same_passage`]); anything doubtful stays
//! as two entries.

use std::collections::{BTreeSet, HashMap};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Book, Library, Result};

/// Where a highlight was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Kobo,
    Kindle,
    Parallax,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Kobo => "Kobo",
            Self::Kindle => "Kindle",
            Self::Parallax => "Parallax",
        }
    }
}

/// Where to open the reader; the reader's `ReaderPlace`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HighlightPlace {
    pub href: String,
    pub cfi: Option<String>,
    pub quote: Option<String>,
    pub fraction: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Highlight {
    /// Stable while the highlight is: names one stored copy.
    pub key: String,
    pub book_id: i64,
    pub text: Option<String>,
    pub note: Option<String>,
    pub chapter: Option<String>,
    /// Only highlights made in Parallax have a colour.
    pub color: Option<String>,
    /// Everywhere it was made, without repeats.
    pub sources: Vec<Source>,
    pub created: Option<String>,
    pub modified: Option<String>,
    /// Whether any device still has it. `None` if no device ever did.
    pub on_device: Option<bool>,
    /// Reading order within the book, in the device's own units if it came
    /// from one, otherwise how far through the book it is.
    pub position: f64,
    /// `None` when the passage can't be found in the library's copy, so the
    /// book can only be opened where you left off.
    pub place: Option<HighlightPlace>,
}

/// Which highlights to keep; every part that is set must match.
#[derive(Debug, Default, Clone)]
pub struct HighlightFilter {
    /// Words that must all appear in the text, note, title or authors.
    pub search: Option<String>,
    pub book_id: Option<i64>,
    pub source: Option<Source>,
    pub has_note: bool,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HighlightSort {
    #[default]
    Newest,
    Book,
}

/// The reader takes at most this much of a passage to find it by.
const MAX_QUOTE: usize = 1_000;

fn quoted(text: Option<&str>) -> Option<String> {
    text.map(|t| t.chars().take(MAX_QUOTE).collect())
}

/// One stored highlight, before copies of a passage are put together.
struct Stored {
    highlight: Highlight,
    /// The device's serial, or empty for Parallax.
    origin: String,
}

/// Shorter passages than this can easily recur ("So it goes."), so they only
/// count as the same passage when the two copies point at the same place.
const DISTINCT_CHARS: usize = 40;

fn words(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A Kindle's "Page 12" says where something is, not which chapter it's in.
pub fn is_page(chapter: &str) -> bool {
    chapter
        .strip_prefix("Page ")
        .is_some_and(|n| !n.is_empty() && n.chars().all(char::is_alphanumeric))
}

/// Whether `b`, with the same text as `a` in the same book, is the same
/// highlight made somewhere else. They must come from different places, must
/// not carry different notes, and must not point at different parts of the
/// book.
fn same_passage(a: &Stored, b: &Stored, text: &str) -> bool {
    if a.origin == b.origin {
        return false;
    }
    let (a, b) = (&a.highlight, &b.highlight);
    if let (Some(x), Some(y)) = (&a.note, &b.note)
        && words(x) != words(y)
    {
        return false;
    }
    let long = text.chars().count() >= DISTINCT_CHARS;
    if let (Some(x), Some(y)) = (&a.place, &b.place) {
        return x.href == y.href && (long || x.cfi == y.cfi);
    }
    let chapter = |h: &Highlight| h.chapter.clone().filter(|c| !is_page(c));
    if let (Some(x), Some(y)) = (chapter(a), chapter(b))
        && x != y
    {
        return false;
    }
    long
}

fn merge(into: &mut Highlight, other: Highlight) {
    into.note = into.note.take().or(other.note);
    into.chapter = match (into.chapter.take(), other.chapter) {
        (Some(a), Some(b)) if is_page(&a) && !is_page(&b) => Some(b),
        (a, b) => a.or(b),
    };
    into.color = into.color.take().or(other.color);
    into.sources.extend(other.sources);
    into.sources.sort();
    into.sources.dedup();
    into.created = [into.created.take(), other.created]
        .into_iter()
        .flatten()
        .min_by_key(|d| sortable(d));
    into.modified = [into.modified.take(), other.modified]
        .into_iter()
        .flatten()
        .max_by_key(|d| sortable(d));
    into.on_device = match (into.on_device, other.on_device) {
        (Some(a), Some(b)) => Some(a || b),
        (a, b) => a.or(b),
    };
    into.place = into.place.take().or(other.place);
}

/// Kobo writes `2026-10-20 20:00:00.000` in places and Parallax RFC 3339.
fn sortable(date: &str) -> String {
    date.replace(' ', "T")
}

impl Highlight {
    /// When it was made, or last changed if that's all that is known.
    pub fn date(&self) -> Option<&str> {
        self.created.as_deref().or(self.modified.as_deref())
    }
}

fn filled(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty())
}

impl Library {
    /// Every highlight and note in the library, copies of a passage put
    /// together, in no particular order; see [`select_highlights`].
    pub fn highlights(&self) -> Result<Vec<Highlight>> {
        let mut stored = self.stored_reader_highlights(None)?;
        stored.extend(self.stored_device_highlights()?);

        let mut out: Vec<Vec<Stored>> = Vec::new();
        // Clusters that share a book and text, by index into `out`.
        let mut seen: HashMap<(i64, String), Vec<usize>> = HashMap::new();
        for item in stored {
            let Some(text) = item.highlight.text.as_deref().map(words) else {
                out.push(vec![item]);
                continue;
            };
            let clusters = seen
                .entry((item.highlight.book_id, text.clone()))
                .or_default();
            let found = clusters
                .iter()
                .copied()
                .find(|&i| out[i].iter().all(|a| same_passage(a, &item, &text)));
            if let Some(i) = found {
                out[i].push(item);
            } else {
                clusters.push(out.len());
                out.push(vec![item]);
            }
        }
        Ok(out
            .into_iter()
            .filter_map(|cluster| {
                // A device's position is what orders a device's highlights.
                let position = cluster
                    .iter()
                    .find(|s| !s.origin.is_empty())
                    .map(|s| s.highlight.position);
                let mut copies = cluster.into_iter().map(|s| s.highlight);
                let mut first = copies.next()?;
                for copy in copies {
                    merge(&mut first, copy);
                }
                first.position = position.unwrap_or(first.position);
                Some(first)
            })
            .collect())
    }

    /// A book's highlights made in Parallax, in reading order, without the
    /// bare page bookmarks of a comic.
    pub fn parallax_highlights(&self, book_id: i64) -> Result<Vec<crate::ReaderHighlight>> {
        let mut items = self.reader_highlights(book_id)?;
        items.retain(|h| !is_bare_bookmark(&h.href, h.note.as_deref()));
        Ok(items)
    }

    /// How many highlights and notes a book has, from devices and Parallax.
    pub fn highlight_count(&self, book_id: i64) -> Result<usize> {
        Ok(self.annotation_count(book_id)? + self.parallax_highlights(book_id)?.len())
    }

    /// Each book's file hash, which names it for good, unlike its id.
    pub fn file_hashes(&self) -> Result<HashMap<i64, String>> {
        let mut stmt = self.conn.prepare("SELECT id, file_hash FROM books")?;
        let hashes = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(hashes)
    }

    fn stored_reader_highlights(&self, book_id: Option<i64>) -> Result<Vec<Stored>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, book_id, cfi, href, fraction, text, note, color, created_at, updated_at
             FROM reader_highlights WHERE ?1 IS NULL OR book_id = ?1
             ORDER BY book_id, fraction, id",
        )?;
        let rows = stmt.query_map(params![book_id], |r| {
            let id: i64 = r.get(0)?;
            let cfi: String = r.get(2)?;
            let href: String = r.get(3)?;
            let fraction: f64 = r.get(4)?;
            let mut text = filled(r.get(5)?);
            let note = filled(r.get(6)?);
            let comic = href.starts_with("comic-page/");
            // A comic's "text" is only the page's number.
            let chapter = if comic { text.take() } else { None };
            Ok((
                is_bare_bookmark(&href, note.as_deref()),
                Stored {
                    origin: String::new(),
                    highlight: Highlight {
                        key: format!("parallax:{id}"),
                        book_id: r.get(1)?,
                        place: Some(HighlightPlace {
                            href,
                            // A comic's page is all there is to its place.
                            cfi: (!comic).then_some(cfi),
                            quote: quoted(text.as_deref()),
                            fraction: Some(fraction),
                        }),
                        text,
                        note,
                        chapter,
                        color: Some(r.get(7)?),
                        sources: vec![Source::Parallax],
                        created: r.get(8)?,
                        modified: r.get(9)?,
                        on_device: None,
                        position: fraction,
                    },
                },
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (bookmark, stored) = row?;
            if !bookmark {
                out.push(stored);
            }
        }
        Ok(out)
    }

    fn stored_device_highlights(&self) -> Result<Vec<Stored>> {
        let mut stmt = self.conn.prepare(
            "SELECT bookmark_id, device_serial, book_id, text, note, chapter, position, created,
                    modified, on_device, reader_cfi, reader_href, reader_fraction
             FROM annotations WHERE kind <> 'bookmark'
             ORDER BY book_id, device_serial, position, bookmark_id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let serial: String = r.get(1)?;
            // Parallax names what it reads from a Kindle; Kobo ids are UUIDs.
            let source = if id.starts_with("clip-") || id.starts_with("krds-") {
                Source::Kindle
            } else {
                Source::Kobo
            };
            let text = filled(r.get(3)?);
            let cfi: Option<String> = r.get(10)?;
            let place = match cfi {
                Some(cfi) => Some(HighlightPlace {
                    href: r.get(11)?,
                    cfi: Some(cfi),
                    quote: quoted(text.as_deref()),
                    fraction: r.get(12)?,
                }),
                None => None,
            };
            Ok(Stored {
                origin: serial.clone(),
                highlight: Highlight {
                    key: format!("device:{serial}:{id}"),
                    book_id: r.get(2)?,
                    text,
                    note: filled(r.get(4)?),
                    chapter: filled(r.get(5)?),
                    color: None,
                    sources: vec![source],
                    created: r.get(7)?,
                    modified: r.get(8)?,
                    on_device: Some(r.get(9)?),
                    position: r.get(6)?,
                    place,
                },
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            let stored = row?;
            if stored.highlight.text.is_some() || stored.highlight.note.is_some() {
                out.push(stored);
            }
        }
        Ok(out)
    }
}

fn is_bare_bookmark(href: &str, note: Option<&str>) -> bool {
    href.starts_with("comic-page/") && note.is_none_or(|n| n.trim().is_empty())
}

/// The highlights that match `filter`, sorted. Highlights of books not in
/// `books` are left out.
pub fn select_highlights(
    books: &[Book],
    items: Vec<Highlight>,
    filter: &HighlightFilter,
    sort: HighlightSort,
) -> Vec<Highlight> {
    let books: HashMap<i64, (String, String)> = books
        .iter()
        .map(|b| {
            let about = format!("{}\n{}", b.title, b.authors.join("\n")).to_lowercase();
            (b.id, (b.title.to_lowercase(), about))
        })
        .collect();
    let terms: BTreeSet<String> = filter
        .search
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut out: Vec<Highlight> = items
        .into_iter()
        .filter(|h| {
            let Some((_, about)) = books.get(&h.book_id) else {
                return false;
            };
            if filter.book_id.is_some_and(|id| id != h.book_id)
                || filter.source.is_some_and(|s| !h.sources.contains(&s))
                || (filter.has_note && h.note.is_none())
                || filter.color.is_some() && filter.color != h.color
            {
                return false;
            }
            if terms.is_empty() {
                return true;
            }
            let own = [h.text.as_deref(), h.note.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            terms.iter().all(|t| own.contains(t) || about.contains(t))
        })
        .collect();
    let by_book = |a: &Highlight, b: &Highlight| {
        (&books[&a.book_id].0, a.book_id)
            .cmp(&(&books[&b.book_id].0, b.book_id))
            .then(a.position.total_cmp(&b.position))
            .then_with(|| a.key.cmp(&b.key))
    };
    match sort {
        HighlightSort::Book => out.sort_by(by_book),
        HighlightSort::Newest => out.sort_by(|a, b| {
            b.date()
                .map(sortable)
                .cmp(&a.date().map(sortable))
                .then_with(|| by_book(a, b))
        }),
    }
    out
}
