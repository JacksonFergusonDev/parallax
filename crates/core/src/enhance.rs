//! "Enhance and organise": proposing metadata for library books,
//! and applying the ones the user accepts.
//!
//! Proposals only fill gaps: authors when the book has none, a series when the book has none (or its number
//! when only that is missing), genres the book isn't already tagged with and
//! a description when it has none.
//! Local clues come first: the series Nickel shows on a connected Kobo and
//! the Kobo folder a book sits in ("KEpub/Fantasy/…"). Then the online
//! sources in `parallax-metadata`. Genres always use the standard names
//! ("Science Fiction", never "Sci-Fi"), so every source fills the same tag
//! and collections made from them don't split.

mod comic;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use parallax_device::DeviceBook;
use parallax_device_kobo::KoboDevice;
use parallax_epub::{Contributor, Identifier};
use parallax_library::{
    Book, Kind, Library, LibraryHandle, MetadataField, MetadataSources, SnapshotOp,
};
use parallax_metadata::comics::{Catalog, CatalogRecord, IssueChoice, MatchError, allows_url};
use parallax_metadata::genres;
use parallax_types::{BookId, ContentId, MetadataSource, Recorded};

use crate::genres::folder_genre;
use parallax_metadata::{CachedFetcher, Confidence, Fetch, FetchError, HttpFetcher, Lookup, Query};
use serde::{Deserialize, Serialize};

use crate::settings::{GOOGLE_BOOKS_KEY, METRON_TOKEN};

/// Lookups run for this many books at once; each service is paced anyway.
const WORKERS: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ProposedSeries {
    pub name: String,
    pub index: Option<String>,
    /// Where it came from: "Kobo", "Wikidata"…
    pub source: MetadataSource,
    /// Selected by default.
    pub confident: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ProposedGenre {
    pub name: String,
    pub sources: Vec<MetadataSource>,
    pub confident: bool,
}

/// Who wrote a book that doesn't say.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ProposedAuthors {
    pub names: Vec<String>,
    /// Where they came from: "Apple Books", "Same series in your library"…
    pub sources: Vec<MetadataSource>,
    pub confident: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Proposal {
    pub book_id: BookId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authors: Option<ProposedAuthors>,
    pub series: Option<ProposedSeries>,
    pub genres: Vec<ProposedGenre>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<ProposedDetails>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<CatalogRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<IssueChoice>,
    /// Sources that couldn't be asked.
    pub problems: Vec<String>,
}

impl Proposal {
    pub fn is_empty(&self) -> bool {
        self.authors.is_none()
            && self.series.is_none()
            && self.genres.is_empty()
            && self.details.is_none()
            && self.issues.is_empty()
    }

    /// Accepts only what this is confident of.
    pub fn confident(&self) -> Accepted {
        let authors = self.authors.as_ref().filter(|a| a.confident);
        let series = self.series.as_ref().filter(|s| s.confident);
        let genres = || self.genres.iter().filter(|g| g.confident);
        let details = self.details.as_ref().filter(|d| d.confident);
        // The catalog's record belongs with anything taken from it.
        let record = self.record.as_ref().filter(|r| {
            let catalog = r.catalog.source();
            details.is_some()
                || authors.is_some_and(|a| a.sources.contains(&catalog))
                || series.is_some_and(|s| s.source == catalog)
                || genres().any(|g| g.sources.contains(&catalog))
        });
        Accepted {
            book_id: self.book_id,
            authors: authors.map_or_default(|a| a.names.clone()),
            author_sources: authors.map_or_default(|a| recorded(&a.sources)),
            series: series.map(|s| (s.name.clone(), s.index.clone())),
            genres: genres().map(|g| g.name.clone()).collect(),
            details: details.map(|d| d.values.clone()),
            record: record.cloned(),
            series_source: series.map(|s| s.source.into()),
            genre_sources: genres()
                .map(|g| (g.name.clone(), recorded(&g.sources)))
                .collect(),
            details_source: details.and_then(|d| d.source).map(Recorded::from),
        }
    }
}

/// Sources as they're saved.
fn recorded(sources: &[MetadataSource]) -> Vec<Recorded<MetadataSource>> {
    sources.iter().copied().map(Recorded::from).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Details {
    pub contributors: Vec<Contributor>,
    pub description: Option<String>,
    pub publisher: Option<String>,
}

impl Details {
    fn is_empty(&self) -> bool {
        self.contributors.is_empty() && self.description.is_none() && self.publisher.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ProposedDetails {
    #[serde(flatten)]
    pub values: Details,
    pub confident: bool,
    /// Where a book's description came from: "Apple Books"… Comics name
    /// their catalog record instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<MetadataSource>,
}

/// What the user accepted for one book.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Accepted {
    pub book_id: BookId,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub author_sources: Vec<Recorded<MetadataSource>>,
    pub series: Option<(String, Option<String>)>,
    pub genres: Vec<String>,
    #[serde(default)]
    pub details: Option<Details>,
    #[serde(default)]
    pub record: Option<CatalogRecord>,
    #[serde(default)]
    pub series_source: Option<Recorded<MetadataSource>>,
    #[serde(default)]
    pub genre_sources: HashMap<String, Vec<Recorded<MetadataSource>>>,
    #[serde(default)]
    pub details_source: Option<Recorded<MetadataSource>>,
}

impl Accepted {
    /// Nothing for the book yet.
    pub fn none(book_id: BookId) -> Self {
        Self {
            book_id,
            authors: Vec::new(),
            author_sources: Vec::new(),
            series: None,
            genres: Vec::new(),
            details: None,
            record: None,
            series_source: None,
            genre_sources: HashMap::new(),
            details_source: None,
        }
    }
}

/// What a connected Kobo knows about library books, by library id.
#[derive(Debug, Default)]
pub struct DeviceClues {
    /// (series, number) Nickel shows.
    series: HashMap<BookId, (String, Option<String>)>,
    /// The genre the book's folder names, by its standard name.
    folder: HashMap<BookId, &'static str>,
}

impl DeviceClues {
    pub fn read(
        library: &mut impl LibraryHandle,
        device: &KoboDevice,
    ) -> parallax_device_kobo::Result<Self> {
        let books = device.open_db()?.books()?;
        let copies = library
            .with(|library| library.device_copies(&device.version().serial))
            .unwrap_or_default();
        let by_content: HashMap<&ContentId, BookId> =
            copies.iter().map(|c| (&c.content_id, c.book_id)).collect();
        Ok(Self::from_books(&books, &by_content))
    }

    fn from_books(books: &[DeviceBook], library_ids: &HashMap<&ContentId, BookId>) -> Self {
        let mut clues = Self::default();
        for book in books {
            let folder = book.path.as_ref().and_then(folder_genre);
            let Some(&id) = library_ids.get(&book.id) else {
                continue;
            };
            if let Some(series) = &book.series {
                clues
                    .series
                    .insert(id, (series.clone(), book.series_number.clone()));
            }
            if let Some(genre) = folder {
                clues.folder.insert(id, genre);
            }
        }
        clues
    }
}

/// The standard genre of a tag, or the tag itself, for comparing.
fn genre_key(tag: &str) -> String {
    genres::from_label(tag).map_or_else(|| tag.to_lowercase(), |g| g.name.to_lowercase())
}

/// Why lookups can't start.
#[derive(Debug, thiserror::Error)]
pub enum FetcherError {
    #[error(transparent)]
    Http(#[from] FetchError),
    /// The cache of earlier responses couldn't be opened.
    #[error(transparent)]
    Cache(#[from] rusqlite::Error),
}

/// The online fetcher, caching responses beside the library for 30 days.
pub fn fetcher(
    library: &mut impl LibraryHandle,
) -> Result<CachedFetcher<HttpFetcher>, FetcherError> {
    let http = HttpFetcher::new()?;
    Ok(CachedFetcher::open(
        http,
        &library.with(|library| library.root().join("metadata-cache.sqlite")),
    )?)
}

/// Builds the proposal for one book from local clues and a lookup.
pub fn proposal(book: &Book, clues: &DeviceClues, lookup: Option<&Lookup>) -> Proposal {
    let mut out = Proposal {
        book_id: book.id,
        authors: lookup
            .and_then(|l| l.authors.as_ref())
            .filter(|_| lacks_authors(book))
            .map(|found| ProposedAuthors {
                names: found.names.clone(),
                sources: found.sources.clone(),
                confident: found.confidence == Confidence::High,
            }),
        series: None,
        genres: Vec::new(),
        details: None,
        record: None,
        issues: Vec::new(),
        problems: lookup.map_or_default(|l| l.problems.clone()),
    };

    let online_series = lookup
        .and_then(|l| l.series.as_ref())
        .map(|s| ProposedSeries {
            name: s.name.clone(),
            index: s.index.clone(),
            source: s.source,
            confident: s.confidence == Confidence::High,
        });
    let kobo_series = clues
        .series
        .get(&book.id)
        .map(|(name, index)| ProposedSeries {
            name: name.clone(),
            index: index.clone(),
            source: MetadataSource::Kobo,
            confident: true,
        });
    out.series = match &book.series {
        None if can_fill_series(book) => kobo_series.or(online_series).map(|mut series| {
            if book.metadata_locked(MetadataField::SeriesIndex) {
                series.index = None;
            }
            series
        }),
        // Same series, number missing: propose just the number.
        Some(current) if can_fill_series_index(book) => kobo_series
            .into_iter()
            .chain(online_series)
            .find(|s| s.name.eq_ignore_ascii_case(current) && s.index.is_some()),
        _ => None,
    };

    if book.metadata_locked(MetadataField::Tags) {
        return out;
    }
    let mut have: Vec<String> = book.tags.iter().map(|t| genre_key(t)).collect();
    let mut add = |name: String, sources: Vec<MetadataSource>, confident: bool| {
        let key = genre_key(&name);
        if !have.contains(&key) {
            have.push(key);
            out.genres.push(ProposedGenre {
                name,
                sources,
                confident,
            });
        }
    };
    if let Some(folder) = clues.folder.get(&book.id) {
        add((*folder).to_owned(), vec![MetadataSource::KoboFolder], true);
    }
    for g in lookup.map_or_default(|l| l.genres.as_slice()) {
        add(
            g.name.clone(),
            g.sources.clone(),
            g.confidence == Confidence::High,
        );
    }
    out
}

/// Whether any of a book's tags is a genre.
pub fn has_genre(book: &Book) -> bool {
    book.tags.iter().any(|t| genres::from_label(t).is_some())
}

fn can_fill_series(book: &Book) -> bool {
    book.series.is_none() && !book.metadata_locked(MetadataField::Series)
}

fn can_fill_series_index(book: &Book) -> bool {
    book.series_index.is_none() && !book.metadata_locked(MetadataField::SeriesIndex)
}

fn lacks_description(book: &Book) -> bool {
    !book.metadata_locked(MetadataField::Description)
        && book
            .description
            .as_deref()
            .is_none_or(|d| d.trim().is_empty())
}

fn lacks_authors(book: &Book) -> bool {
    known_authors(book).is_empty() && !book.metadata_locked(MetadataField::Authors)
}

/// A book's authors, unless all it has is calibre's "Unknown".
pub(crate) fn known_authors(book: &Book) -> &[String] {
    let unknown = |a: &String| a.trim().is_empty() || a.trim().eq_ignore_ascii_case("unknown");
    if book.authors.iter().all(unknown) {
        &[]
    } else {
        &book.authors
    }
}

/// Who wrote the library's other books in each series, by lower-case series
/// name. A series whose books share nobody is left out.
fn authors_by_series(library: &Library) -> HashMap<String, Vec<String>> {
    let mut series: HashMap<String, Vec<String>> = HashMap::new();
    for book in library.books().unwrap_or_default() {
        let Some(name) = &book.series else { continue };
        let authors = known_authors(&book);
        if authors.is_empty() {
            continue;
        }
        series
            .entry(name.to_lowercase())
            .and_modify(|shared| shared.retain(|a| authors.contains(a)))
            .or_insert_with(|| authors.to_vec());
    }
    series.retain(|_, authors| !authors.is_empty());
    series
}

/// The author in a file named "Title - Author" or "Author - Title".
fn author_in_file_name(book: &Book) -> Option<String> {
    let file = std::path::Path::new(&book.original_name)
        .file_stem()?
        .to_str()?;
    let (left, right) = file.split_once(" - ")?;
    let title = parallax_metadata::title_keys(&book.title);
    let is_title = |part: &str| {
        parallax_metadata::title_keys(part)
            .iter()
            .any(|key| title.contains(key))
    };
    let author = match (is_title(left), is_title(right)) {
        (true, false) => right,
        (false, true) => left,
        _ => return None,
    }
    .trim();
    let named = author.split_whitespace().count() > 1 && !author.contains(char::is_numeric);
    named
        .then(|| parallax_library::normalize_authors(&[author.to_owned()]))?
        .into_iter()
        .next()
}

/// Weighs what was found online against the rest of the series and the file
/// name. Two of them agreeing is enough to be sure.
fn choose_authors(
    online: Option<ProposedAuthors>,
    series: Option<&Vec<String>>,
    file: Option<String>,
) -> Option<ProposedAuthors> {
    let agree = |a: &[String], b: &[String]| {
        a.iter().any(|a| {
            b.iter()
                .any(|b| parallax_metadata::surname(a) == parallax_metadata::surname(b))
        })
    };
    let series = series.map(|names| ProposedAuthors {
        names: names.clone(),
        sources: vec![MetadataSource::SameSeries],
        confident: true,
    });
    let file = file.map(|name| ProposedAuthors {
        names: vec![name],
        sources: vec![MetadataSource::FileName],
        confident: false,
    });
    let mut found: Vec<ProposedAuthors> = [online, series, file].into_iter().flatten().collect();
    // A sure answer beats an unsure one; otherwise online comes first.
    found.sort_by_key(|f| !f.confident);
    let (best, others) = found.split_first_mut()?;
    for other in others {
        if agree(&best.names, &other.names) {
            best.confident = true;
            best.sources.append(&mut other.sources);
        }
    }
    Some(best.clone())
}

fn lacks_contributors(book: &Book) -> bool {
    book.contributors.as_ref().is_none_or(Vec::is_empty)
        && !book.metadata_locked(MetadataField::Contributors)
}

/// Whether there are still gaps an online lookup might fill.
fn needs_lookup(book: &Book) -> bool {
    can_fill_series(book)
        || (book.series.is_some() && can_fill_series_index(book))
        || (!book.metadata_locked(MetadataField::Tags) && !has_genre(book))
        || lacks_authors(book)
        || (book.kind == Kind::Book && lacks_description(book))
        || (book.kind != Kind::Book
            && (lacks_description(book)
                || (book.publisher.is_none()
                    && (book.kind == Kind::Comic || book.isbn().is_some()))
                || (book.kind == Kind::Comic && lacks_contributors(book))))
}

pub struct Options {
    general: parallax_metadata::Options,
    metron_token: Option<String>,
    comic_files: HashMap<BookId, PathBuf>,
    selected_issue: Option<(BookId, u64)>,
    authors_by_series: HashMap<String, Vec<String>>,
}

impl Options {
    pub fn select_metron_issue(&mut self, book_id: BookId, issue_id: u64) {
        self.selected_issue = Some((book_id, issue_id));
    }
}

/// Lookup options from the library's settings.
pub fn options(library: &Library, books: &[Book]) -> Options {
    Options {
        general: parallax_metadata::Options {
            google_books_key: GOOGLE_BOOKS_KEY.get(library),
        },
        metron_token: METRON_TOKEN.get(library).filter(|s| !s.trim().is_empty()),
        comic_files: books
            .iter()
            .filter(|book| book.kind != Kind::Book)
            .map(|book| (book.id, library.book_file(book.id)))
            .collect(),
        selected_issue: None,
        authors_by_series: if books.iter().any(lacks_authors) {
            authors_by_series(library)
        } else {
            HashMap::new()
        },
    }
}

fn propose_book(
    book: &Book,
    options: &Options,
    fetch: &dyn Fetch,
    clues: &DeviceClues,
) -> Proposal {
    let mut result = look_up(book, options, fetch, clues);
    if lacks_authors(book) {
        result.authors = choose_authors(
            result.authors.take(),
            book.series
                .as_ref()
                .and_then(|s| options.authors_by_series.get(&s.to_lowercase())),
            author_in_file_name(book),
        );
    }
    result
}

fn look_up(book: &Book, options: &Options, fetch: &dyn Fetch, clues: &DeviceClues) -> Proposal {
    if !needs_lookup(book) {
        return proposal(book, clues, None);
    }
    let mut problem = None;
    if book.kind != Kind::Book {
        let file = options.comic_files.get(&book.id).map(PathBuf::as_path);
        let selected = options
            .selected_issue
            .filter(|(id, _)| *id == book.id)
            .map(|(_, issue)| issue);
        match comic::lookup(fetch, book, file, options.metron_token.as_deref(), selected) {
            Ok(Some(found)) => {
                let mut lookup = found.lookup();
                if let Some(series) = &mut lookup.series
                    && series.index.is_some()
                    && let Some(local) = &book.series
                {
                    // An edition match can fill the number while preserving a local alias.
                    series.name.clone_from(local);
                }
                let mut result = proposal(book, clues, Some(&lookup));
                if lacks_authors(book) && !found.authors.is_empty() {
                    result.authors = Some(ProposedAuthors {
                        names: found.authors,
                        sources: vec![found.record.catalog.source()],
                        confident: found.confidence == Confidence::High,
                    });
                }
                let details = Details {
                    contributors: if lacks_contributors(book) {
                        found
                            .contributors
                            .into_iter()
                            .map(|c| Contributor {
                                name: c.name,
                                role: c.role.into(),
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                    description: lacks_description(book)
                        .then_some(found.description)
                        .flatten(),
                    publisher: book
                        .publisher
                        .is_none()
                        .then_some(found.publisher)
                        .flatten(),
                };
                if !details.is_empty() {
                    result.details = Some(ProposedDetails {
                        values: details,
                        // Manga credits and synopses describe the series. Review
                        // them before applying them to an individual volume.
                        confident: found.confidence == Confidence::High && book.kind == Kind::Comic,
                        source: Some(found.record.catalog.source()),
                    });
                }
                if result.details.is_some()
                    || result
                        .authors
                        .as_ref()
                        .is_some_and(|a| a.sources.contains(&found.record.catalog.source()))
                    || result
                        .series
                        .as_ref()
                        .is_some_and(|s| s.source == found.record.catalog.source())
                    || result
                        .genres
                        .iter()
                        .any(|g| g.sources.contains(&found.record.catalog.source()))
                {
                    result.record = Some(found.record);
                }
                return result;
            }
            Ok(None) if selected.is_some() => {
                let mut result = proposal(book, clues, None);
                result
                    .problems
                    .push("Metron could not find the selected issue".into());
                return result;
            }
            Ok(None) => {}
            Err(MatchError::Ambiguous(issues)) => {
                let mut result = proposal(book, clues, None);
                result.issues = issues;
                return result;
            }
            Err(error) => {
                let catalog = if book.kind == Kind::Manga {
                    Catalog::Mangainfo
                } else {
                    Catalog::Metron
                };
                problem = Some(format!("{}: {error}", catalog.label()));
            }
        }
    }
    let isbn = book.isbn();
    let lookup = (book.kind == Kind::Book || isbn.is_some()).then(|| {
        parallax_metadata::lookup(
            fetch,
            &Query {
                title: book.title.clone(),
                authors: known_authors(book).to_vec(),
                isbn,
                description: book.kind == Kind::Book && lacks_description(book),
            },
            &options.general,
        )
    });
    let mut result = proposal(book, clues, lookup.as_ref());
    if let Some(found) = lookup.and_then(|l| l.description) {
        result.details = Some(ProposedDetails {
            values: Details {
                description: Some(found.text),
                ..Details::default()
            },
            // The stores answer in their own language; a book in another
            // one is reviewed before its description is used.
            confident: found.confidence == Confidence::High
                && book
                    .language
                    .as_deref()
                    .is_none_or(|l| l.to_ascii_lowercase().starts_with("en")),
            source: Some(found.source),
        });
    }
    result.problems.extend(problem);
    result
}

/// Proposals for `books`, looked up a few at a time. Takes copies of the
/// books so callers needn't hold the library while the network is slow.
/// `on_progress(done, total, title)` is called as each book finishes.
pub fn propose(
    books: &[Book],
    options: &Options,
    fetch: &dyn Fetch,
    clues: &DeviceClues,
    on_progress: impl Fn(usize, usize, &str) + Sync,
) -> Vec<Proposal> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Proposal>>> = Mutex::new(vec![None; books.len()]);
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(books.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(book) = books.get(i) else {
                        break;
                    };
                    let p = propose_book(book, options, fetch, clues);
                    results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)[i] = Some(p);
                    let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                    on_progress(n, books.len(), &book.title);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .into_iter()
        .flatten()
        .collect()
}

/// Applies accepted changes; returns the updated books.
pub fn apply(library: &mut Library, accepted: &[Accepted]) -> parallax_library::Result<Vec<Book>> {
    if !accepted.is_empty() {
        library.snapshot(
            SnapshotOp::Enhance,
            Some(&format!("{} books", accepted.len())),
        )?;
    }
    save(library, accepted)
}

/// [`apply`] as part of a larger change that has saved its own snapshot.
pub(crate) fn save(
    library: &mut Library,
    accepted: &[Accepted],
) -> parallax_library::Result<Vec<Book>> {
    let mut updated = Vec::new();
    for a in accepted {
        if a.authors.is_empty() && a.series.is_none() && a.genres.is_empty() && a.details.is_none()
        {
            continue;
        }
        let book = library.book(a.book_id)?;
        let mut edit = book.edit();
        let mut sources = MetadataSources::new();
        if lacks_authors(&book) && !a.authors.is_empty() {
            edit.authors.clone_from(&a.authors);
            sources.insert(MetadataField::Authors, a.author_sources.clone());
        }
        if let Some((name, index)) = &a.series {
            if can_fill_series(&book) {
                edit.series = Some(name.clone());
                sources.extend(
                    a.series_source
                        .iter()
                        .map(|s| (MetadataField::Series, vec![s.clone()])),
                );
            }
            if can_fill_series_index(&book)
                && edit
                    .series
                    .as_deref()
                    .is_some_and(|series| series.eq_ignore_ascii_case(name))
            {
                edit.series_index.clone_from(index);
                sources.extend(
                    a.series_source
                        .iter()
                        .map(|s| (MetadataField::SeriesIndex, vec![s.clone()])),
                );
            }
        }
        if !book.metadata_locked(MetadataField::Tags) {
            for g in &a.genres {
                if !edit.tags.iter().any(|t| genre_key(t) == genre_key(g)) {
                    edit.tags.push(g.clone());
                    if let Some(genre_sources) = a.genre_sources.get(g) {
                        sources
                            .entry(MetadataField::Tags)
                            .or_default()
                            .extend(genre_sources.iter().cloned());
                    }
                }
            }
        }
        let details = a.details.as_ref();
        let description = details
            .filter(|_| lacks_description(&book))
            .and_then(|d| d.description.as_deref());
        let mut publisher = None;
        let mut identifiers = Vec::new();
        if book.kind != Kind::Book {
            if let Some(details) = details {
                if lacks_contributors(&book) && !details.contributors.is_empty() {
                    edit.contributors = Some(details.contributors.clone());
                }
                if book.publisher.is_none() && !book.metadata_locked(MetadataField::Publisher) {
                    publisher = details.publisher.as_deref();
                }
            }
            if let Some(record) = &a.record
                && allows_url(record.catalog, &record.url)
            {
                identifiers.push(Identifier {
                    scheme: Some(record.catalog.scheme().into()),
                    value: record.url.clone(),
                });
                if record.catalog == Catalog::Metron
                    && let Some(id) = record.issue_id
                {
                    identifiers.push(Identifier {
                        scheme: Some("metron".into()),
                        value: id.to_string(),
                    });
                }
            }
        }
        if let Some(source) = &a.details_source {
            sources.extend([
                (MetadataField::Contributors, vec![source.clone()]),
                (MetadataField::Description, vec![source.clone()]),
                (MetadataField::Publisher, vec![source.clone()]),
            ]);
        }
        let adds_identifiers = identifiers.iter().any(|id| !book.identifiers.contains(id));
        if edit == book.edit() && description.is_none() && publisher.is_none() && !adds_identifiers
        {
            continue;
        }
        updated.push(library.update_from_lookup(
            &book,
            &edit,
            &identifiers,
            publisher,
            description,
            &sources,
        )?);
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use parallax_metadata::{GenreFound, SeriesFound, Source};

    use super::*;

    fn book(id: BookId, series: Option<&str>, index: Option<&str>, tags: &[&str]) -> Book {
        Book {
            id,
            title: "T".into(),
            authors: vec!["A".into()],
            contributors: None,
            series: series.map(Into::into),
            series_index: index.map(Into::into),
            tags: tags.iter().map(ToString::to_string).collect(),
            language: None,
            publisher: None,
            published: None,
            description: None,
            metadata_origins: parallax_library::MetadataOrigins::new(),
            identifiers: vec![],
            words: None,
            pages: None,
            pages_estimated: true,
            original_name: "t.epub".into(),
            file_size: 1,
            format: parallax_library::Format::Epub,
            kind: parallax_library::Kind::Book,
            direction: parallax_library::Direction::Ltr,
            has_cover: false,
            custom_cover: false,
            cover_upscaled: false,
            repaired: false,
            added_at: String::new(),
            modified_at: String::new(),
        }
    }

    fn device_book(id: &str, path: &str, series: Option<&str>) -> DeviceBook {
        DeviceBook {
            id: id.into(),
            title: "T".into(),
            author: None,
            path: Some(path.into()),
            sideloaded: true,
            series: series.map(Into::into),
            series_number: series.map(|_| "3".into()),
            read_status: parallax_device::ReadStatus::Unread,
            percent_read: 0,
            last_read: None,
            reading_time_secs: None,
            added: None,
            file_size: None,
            collections: vec![],
        }
    }

    fn lookup(series: Option<(&str, &str)>, genres: &[(&str, Confidence)]) -> Lookup {
        Lookup {
            series: series.map(|(name, index)| SeriesFound {
                name: name.into(),
                index: Some(index.into()),
                source: Source::Wikidata,
                confidence: Confidence::High,
            }),
            authors: None,
            genres: genres
                .iter()
                .map(|(name, confidence)| GenreFound {
                    name: (*name).into(),
                    sources: vec![Source::OpenLibrary],
                    confidence: *confidence,
                })
                .collect(),
            description: None,
            problems: vec![],
        }
    }

    #[test]
    fn local_clues_win_and_genres_use_standard_names() {
        let devices = [
            device_book("a", "KEpub/Sci-Fi/a.kepub.epub", Some("Expanse")),
            device_book("b", "KEpub/Fantasy/b.kepub.epub", None),
            device_book("c", "KEpub/To read/c.kepub.epub", None),
        ];
        let ids: HashMap<&ContentId, BookId> = devices
            .iter()
            .zip(1..)
            .map(|(book, id)| (&book.id, BookId::new(id)))
            .collect();
        let clues = DeviceClues::from_books(&devices, &ids);

        let p = proposal(
            &book(BookId::new(1), None, None, &[]),
            &clues,
            Some(&lookup(
                Some(("Other", "9")),
                &[("Science Fiction", Confidence::High)],
            )),
        );
        assert_eq!(
            p.series,
            Some(ProposedSeries {
                name: "Expanse".into(),
                index: Some("3".into()),
                source: MetadataSource::Kobo,
                confident: true
            })
        );
        // The "Sci-Fi" folder and the online genre are one genre, by its
        // standard name.
        let names: Vec<&str> = p.genres.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Science Fiction"]);

        // A non-genre folder ("To read") isn't proposed.
        let p = proposal(
            &book(BookId::new(3), None, None, &[]),
            &clues,
            Some(&lookup(None, &[("Fantasy", Confidence::Low)])),
        );
        assert_eq!(p.series, None);
        assert_eq!(
            p.genres,
            [ProposedGenre {
                name: "Fantasy".into(),
                sources: vec![MetadataSource::OpenLibrary],
                confident: false
            }]
        );
    }

    #[test]
    fn only_confident_proposals_are_accepted() {
        let metron = MetadataSource::Metron;
        let genre = |name: &str, confident| ProposedGenre {
            name: name.into(),
            sources: vec![MetadataSource::OpenLibrary],
            confident,
        };
        let mut p = Proposal {
            book_id: BookId::new(1),
            authors: Some(ProposedAuthors {
                names: vec!["Ann".into()],
                sources: vec![metron],
                confident: true,
            }),
            series: Some(ProposedSeries {
                name: "Saga".into(),
                index: None,
                source: metron,
                confident: false,
            }),
            genres: vec![genre("Fantasy", true), genre("Horror", false)],
            details: None,
            record: Some(CatalogRecord {
                catalog: Catalog::Metron,
                url: "https://metron.cloud/issue/1/".into(),
                issue_id: Some(1),
            }),
            issues: vec![],
            problems: vec![],
        };
        let accepted = p.confident();
        assert_eq!(accepted.authors, ["Ann"]);
        assert_eq!(accepted.series, None);
        assert_eq!(accepted.series_source, None);
        assert_eq!(accepted.genres, ["Fantasy"]);
        assert_eq!(accepted.genre_sources.len(), 1);
        // The author came from the catalog, so its record is kept.
        assert_eq!(accepted.record, p.record);

        p.authors.as_mut().unwrap().confident = false;
        let accepted = p.confident();
        assert!(accepted.authors.is_empty());
        assert_eq!(accepted.record, None, "nothing taken from it");
    }

    #[test]
    fn only_gaps_are_filled() {
        let clues = DeviceClues::default();
        let found = lookup(
            Some(("Dune", "2")),
            &[("Science Fiction", Confidence::High)],
        );
        // Already has a series, a genre tag under another name and a
        // description.
        let mut full = book(BookId::new(1), Some("Dune"), Some("2"), &["sci-fi"]);
        assert!(needs_lookup(&full), "a missing description is a gap");
        full.description = Some("<p>Spice.</p>".into());
        assert!(!needs_lookup(&full));
        assert!(proposal(&full, &clues, Some(&found)).is_empty());
        // Same series without a number: only the number is proposed.
        let p = proposal(
            &book(BookId::new(2), Some("dune"), None, &[]),
            &clues,
            Some(&found),
        );
        assert_eq!(p.series.unwrap().index.as_deref(), Some("2"));
        // A different series is never proposed over an existing one.
        let p = proposal(
            &book(BookId::new(3), Some("Other"), None, &[]),
            &clues,
            Some(&found),
        );
        assert_eq!(p.series, None);
    }

    /// The text each source is sent to the windows and the CLI as.
    #[test]
    fn every_source_is_named_as_before() {
        let clues = DeviceClues::from_books(
            &[device_book("c", "Books/Fantasy/T.epub", Some("Saga"))],
            &HashMap::from([(&ContentId::from("c"), BookId::new(1))]),
        );
        let all = [
            Source::Wikidata,
            Source::OpenLibrary,
            Source::GoogleBooks,
            Source::AppleBooks,
            Source::Mangainfo,
            Source::Metron,
        ];
        let named = [
            "Wikidata",
            "Open Library",
            "Google Books",
            "Apple Books",
            "Mangainfo",
            "Metron",
        ];
        let mut found = lookup(None, &[("Horror", Confidence::High)]);
        found.genres[0].sources = all.to_vec();
        found.series = Some(SeriesFound {
            name: "Saga".into(),
            index: None,
            source: Source::Wikidata,
            confidence: Confidence::High,
        });
        let mut unnamed = book(BookId::new(1), None, None, &[]);
        unnamed.authors = Vec::new();
        let json = serde_json::to_value(proposal(&unnamed, &clues, Some(&found))).unwrap();
        assert_eq!(json["series"]["source"], "Kobo");
        assert_eq!(
            json["genres"][0]["sources"],
            serde_json::json!(["Kobo folder"])
        );
        assert_eq!(json["genres"][1]["sources"], serde_json::json!(named));
        for (source, name) in all.into_iter().zip(named) {
            found.series.as_mut().unwrap().source = source;
            let json =
                serde_json::to_value(proposal(&unnamed, &DeviceClues::default(), Some(&found)))
                    .unwrap();
            assert_eq!(json["series"]["source"], name);
        }

        let chosen = choose_authors(
            None,
            Some(&vec!["Ann Lee".to_owned()]),
            Some("Ann Lee".into()),
        );
        assert_eq!(
            serde_json::to_value(chosen).unwrap()["sources"],
            serde_json::json!(["Same series in your library", "File name"])
        );
    }
}
