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
//! they're known to be in the same place and nothing can be lost by it (see
//! `same_passage`); anything doubtful stays as two entries.

use std::collections::{BTreeSet, HashMap};

use parallax_types::{AnnotationKind, BookId, DeviceKind, DeviceSerial, Timestamp};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::stores::{color_at, kind_at};
use crate::{Book, HighlightColor, Library, Result, cfi};

/// Where a highlight was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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

impl From<DeviceKind> for Source {
    fn from(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Kobo => Self::Kobo,
            DeviceKind::Kindle => Self::Kindle,
        }
    }
}

/// Where to open the reader; the reader's `ReaderPlace`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct HighlightPlace {
    pub href: String,
    pub cfi: Option<String>,
    pub quote: Option<String>,
    pub fraction: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Highlight {
    /// Names one stored copy. Holds the device's serial number, so it is
    /// left out of everything written out; the app sends it alongside.
    #[serde(skip_serializing)]
    pub key: String,
    pub book_id: BookId,
    pub text: Option<String>,
    pub note: Option<String>,
    pub chapter: Option<String>,
    /// Only highlights made in Parallax have a colour.
    pub color: Option<HighlightColor>,
    /// Everywhere it was made, without repeats.
    pub sources: Vec<Source>,
    pub created: Option<Timestamp>,
    pub modified: Option<Timestamp>,
    /// Whether any device still has it. `None` if no device ever did.
    pub on_device: Option<bool>,
    /// Where it comes among its book's highlights, counting from 0. It's
    /// reading order when every one of them has a CFI. Otherwise they can't
    /// all be compared, and they're grouped by where they were made (Kobo,
    /// Kindle, then Parallax), each group in its own order.
    pub position: usize,
    /// `None` when the passage can't be found in the library's copy, so the
    /// book can only be opened where you left off.
    pub place: Option<HighlightPlace>,
}

/// Which highlights to keep; every part that is set must match.
#[derive(Debug, Default, Clone)]
pub struct HighlightFilter {
    /// Words that must all appear in the text, note, title or authors.
    pub search: Option<String>,
    pub book_id: Option<BookId>,
    pub source: Option<Source>,
    pub has_note: bool,
    pub color: Option<HighlightColor>,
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
    /// The device it's from, or `None` for Parallax.
    origin: Option<DeviceSerial>,
    /// Where it is in the units of whatever made it: a Kobo's chapter and
    /// progress, a Kindle's location, or Parallax's fraction of the book.
    at: f64,
}

/// Shorter passages than this can recur within a few pages ("So it goes."),
/// too close together for a device's own position to tell them apart.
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

/// Whether two copies with the same text in the same book are the same
/// highlight made in two places. They must come from different places, must
/// not carry different notes, and must be known to be at the same spot:
///
/// - both with a range in the library's copy: the same file, and ranges that
///   share text. No tolerance is needed beyond that, as two ranges holding the
///   same words can't share some of them and be different passages.
/// - neither with a range, both from the same kind of device: a long passage
///   at exactly the same position in that device's units.
/// - otherwise, nothing shows where one of them is, so they stay apart.
fn same_passage(a: &Stored, b: &Stored, text: &str) -> bool {
    if a.origin == b.origin {
        return false;
    }
    let (first, second) = (&a.highlight, &b.highlight);
    if let (Some(one), Some(other)) = (&first.note, &second.note)
        && words(one) != words(other)
    {
        return false;
    }
    match (&first.place, &second.place) {
        (Some(one), Some(other)) => {
            let range = |place: &HighlightPlace| place.cfi.as_deref().and_then(cfi::parse);
            one.href == other.href
                && range(one)
                    .zip(range(other))
                    .is_some_and(|(x, y)| x == y || x.overlaps(&y))
        }
        (None, None) => {
            first.sources == second.sources
                && text.chars().count() >= DISTINCT_CHARS
                && a.at.total_cmp(&b.at).is_eq()
        }
        _ => false,
    }
}

/// Puts copies of one passage together. Copies that match are only joined when
/// they all match each other: one that could belong with either of two that
/// don't match stays on its own, as do they. So what ends up together doesn't
/// depend on the order the copies were read in.
fn cluster(copies: Vec<Stored>, text: &str) -> Vec<Vec<Stored>> {
    let n = copies.len();
    let matches: Vec<Vec<usize>> = (0..n)
        .map(|i| {
            (0..n)
                .filter(|&j| i == j || same_passage(&copies[i], &copies[j], text))
                .collect()
        })
        .collect();
    // A group is whole when each member matches exactly the same set.
    let mut copies: Vec<Option<Stored>> = copies.into_iter().map(Some).collect();
    let mut out = Vec::new();
    for i in 0..n {
        if copies[i].is_none() {
            continue;
        }
        let whole = matches[i].iter().all(|&j| matches[j] == matches[i]);
        let members: &[usize] = if whole { &matches[i] } else { &[i] };
        out.push(members.iter().filter_map(|&j| copies[j].take()).collect());
    }
    out
}

/// One entry from copies of a passage. Parallax's copy, then ones with a
/// known place, give the wording and the place.
fn combine(mut copies: Vec<Stored>) -> Option<Stored> {
    copies.sort_by(|a, b| {
        let rank = |s: &Stored| (s.origin.is_some(), s.highlight.place.is_none());
        rank(a)
            .cmp(&rank(b))
            .then(a.at.total_cmp(&b.at))
            .then_with(|| a.highlight.date().cmp(&b.highlight.date()))
            .then_with(|| a.highlight.key.cmp(&b.highlight.key))
    });
    // A device's position is what orders a device's highlights.
    let device = copies
        .iter()
        .filter(|s| s.origin.is_some())
        .map(|s| s.at)
        .min_by(f64::total_cmp);
    let mut copies = copies.into_iter();
    let mut first = copies.next()?;
    for copy in copies {
        merge(&mut first.highlight, copy.highlight);
    }
    first.at = device.unwrap_or(first.at);
    Some(first)
}

/// Numbers each book's highlights in the order to show them; see
/// [`Highlight::position`].
fn number(mut items: Vec<Stored>) -> Vec<Highlight> {
    let mut by_book: HashMap<BookId, Vec<Stored>> = HashMap::new();
    for item in items.drain(..) {
        by_book
            .entry(item.highlight.book_id)
            .or_default()
            .push(item);
    }
    let mut out = Vec::new();
    for (_, book) in by_book {
        let places: Vec<_> = book
            .iter()
            .map(|s| {
                let cfi = s.highlight.place.as_ref()?.cfi.as_deref()?;
                cfi::parse(cfi)
            })
            .collect();
        // Either every highlight is compared by CFI or none is, so that the
        // order is a consistent one.
        let comparable = places.iter().all(Option::is_some);
        let mut book: Vec<_> = book.into_iter().zip(places).collect();
        book.sort_by(|(a, p), (b, q)| {
            let start =
                |r: &Option<cfi::Range>| r.as_ref().filter(|_| comparable).map(|r| r.start.clone());
            // Kobo, Kindle, then what was only made in Parallax.
            let made = |s: &Stored| {
                let device = s.highlight.sources.iter().find(|&&s| s != Source::Parallax);
                device.copied().unwrap_or(Source::Parallax)
            };
            start(p)
                .cmp(&start(q))
                .then_with(|| made(a).cmp(&made(b)))
                .then(a.at.total_cmp(&b.at))
                .then_with(|| a.highlight.date().cmp(&b.highlight.date()))
                .then_with(|| a.highlight.key.cmp(&b.highlight.key))
        });
        out.extend(book.into_iter().enumerate().map(|(position, (mut s, _))| {
            s.highlight.position = position;
            s.highlight
        }));
    }
    out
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
        .min_by_key(sortable);
    into.modified = [into.modified.take(), other.modified]
        .into_iter()
        .flatten()
        .max_by_key(sortable);
    into.on_device = match (into.on_device, other.on_device) {
        (Some(a), Some(b)) => Some(a || b),
        (a, b) => a.or(b),
    };
    into.place = into.place.take().or(other.place);
}

/// Kobo writes `2026-10-20 20:00:00.000` in places and Parallax RFC 3339.
fn sortable(date: &Timestamp) -> String {
    date.as_str().replace(' ', "T")
}

impl Highlight {
    /// When it was made, or last changed if that's all that is known.
    pub fn date(&self) -> Option<&Timestamp> {
        self.created.as_ref().or(self.modified.as_ref())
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

        let mut out = Vec::new();
        // Copies that share a book and text.
        let mut same: HashMap<(BookId, String), Vec<Stored>> = HashMap::new();
        for item in stored {
            match item.highlight.text.as_deref().map(words) {
                Some(text) => same
                    .entry((item.highlight.book_id, text))
                    .or_default()
                    .push(item),
                None => out.push(item),
            }
        }
        for ((_, text), copies) in same {
            out.extend(cluster(copies, &text).into_iter().filter_map(combine));
        }
        Ok(number(out))
    }

    /// A book's highlights made in Parallax, in reading order, without the
    /// bare page bookmarks of a comic.
    pub fn parallax_highlights(&self, book_id: BookId) -> Result<Vec<crate::ReaderHighlight>> {
        let mut items = self.reader_highlights(book_id)?;
        items.retain(|h| !is_bare_bookmark(&h.href, h.note.as_deref()));
        Ok(items)
    }

    /// How many highlights and notes a book has; see [`Self::highlight_counts`].
    pub fn highlight_count(&self, book_id: BookId) -> Result<usize> {
        Ok(self
            .count_highlights(Some(book_id))?
            .remove(&book_id)
            .unwrap_or(0))
    }

    /// How many highlights and notes each book has, without reading them.
    /// Books with none are left out.
    ///
    /// This counts every stored copy of what [`Self::highlights`] lists, the
    /// same ones a book's "Highlights and notes" window shows. A passage
    /// highlighted in two places counts twice here, though the list puts the
    /// two together.
    pub fn highlight_counts(&self) -> Result<HashMap<BookId, usize>> {
        self.count_highlights(None)
    }

    fn count_highlights(&self, book_id: Option<BookId>) -> Result<HashMap<BookId, usize>> {
        // The white space `str::trim` removes, so that blank means the same
        // here as when highlights are read. `substr` rather than `LIKE`,
        // which treats `_` as a wildcard.
        let blank = "char(9,10,11,12,13,32,133,160,5760,8192,8193,8194,8195,8196,8197,8198,\
                     8199,8200,8201,8202,8232,8233,8239,8287,12288)";
        let mut stmt = self.conn.prepare(&format!(
            "SELECT book_id, count(*) FROM (
                 SELECT book_id FROM annotations
                 WHERE (?1 IS NULL OR book_id = ?1)
                   AND (trim(coalesce(note, ''), {blank}) <> ''
                        OR (kind <> 'bookmark' AND trim(coalesce(text, ''), {blank}) <> ''))
                 UNION ALL
                 SELECT book_id FROM reader_highlights
                 WHERE (?1 IS NULL OR book_id = ?1)
                   AND (substr(href, 1, 11) <> 'comic-page/'
                        OR trim(coalesce(note, ''), {blank}) <> '')
             ) GROUP BY book_id"
        ))?;
        let counts = stmt
            .query_map(params![book_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(counts)
    }

    fn stored_reader_highlights(&self, book_id: Option<BookId>) -> Result<Vec<Stored>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, book_id, cfi, href, fraction, text, note, color, created_at, updated_at
             FROM reader_highlights WHERE ?1 IS NULL OR book_id = ?1
             ORDER BY book_id, fraction, id",
        )?;
        let rows = stmt.query_map(params![book_id], |r| {
            let id: crate::HighlightId = r.get(0)?;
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
                    origin: None,
                    at: fraction,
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
                        color: Some(color_at(r, 7)?),
                        sources: vec![Source::Parallax],
                        created: r.get(8)?,
                        modified: r.get(9)?,
                        on_device: None,
                        position: 0,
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
                    modified, on_device, reader_cfi, reader_href, reader_fraction, kind, source
             FROM annotations
             ORDER BY book_id, device_serial, position, bookmark_id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let serial: DeviceSerial = r.get(1)?;
            let source = Source::from(r.get::<_, DeviceKind>(14)?);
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
            let note = filled(r.get(4)?);
            // A marked page is only worth listing for what you wrote on it.
            let bare = kind_at(r, 13)? == AnnotationKind::Bookmark && note.is_none();
            let stored = Stored {
                origin: Some(serial.clone()).filter(|s| !s.as_str().is_empty()),
                at: r.get(6)?,
                highlight: Highlight {
                    key: format!("device:{serial}:{id}"),
                    book_id: r.get(2)?,
                    text,
                    note,
                    chapter: filled(r.get(5)?),
                    color: None,
                    sources: vec![source],
                    created: r.get(7)?,
                    modified: r.get(8)?,
                    on_device: Some(r.get(9)?),
                    position: 0,
                    place,
                },
            };
            Ok((bare, stored))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (bare, stored) = row?;
            if !bare && (stored.highlight.text.is_some() || stored.highlight.note.is_some()) {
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
    let books: HashMap<BookId, (String, String)> = books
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
            .then(a.position.cmp(&b.position))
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
