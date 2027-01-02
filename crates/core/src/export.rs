//! Exporting library books into one ZIP archive, or a folder, organised by a
//! template. Each book is written with its edited metadata and cover, as an
//! EPUB (comics stay CBZ) or converted to KEPUB.
//!
//! An archive also holds [`MANIFEST`], which records what the EPUB can't
//! carry (identifiers, publisher, description, language, and whether a comic
//! is manga), so importing the archive into Parallax restores it. The app can
//! add its settings to the manifest; reading history is never included.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use parallax_convert::Converter;
use parallax_epub::{Contributor, Identifier};
use parallax_library::{Book, Direction, Format, Kind, Library, LibraryHandle};
use parallax_metadata::genres;
use parallax_types::{BookId, Timestamp};
use serde::{Deserialize, Serialize};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

/// The file inside an exported archive that describes its books.
pub const MANIFEST: &str = "parallax.json";
/// The manifest's format. Readers ignore fields they don't know.
pub const MANIFEST_VERSION: u32 = 1;
/// Manifests larger than this aren't read.
const MANIFEST_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Each author's books in a folder, series books numbered.
pub const DEFAULT_TEMPLATE: &str = "{author}/[{series} {series_index} - ]{title}";

/// Ready-made ways to organise an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Organisation {
    Author,
    AuthorSeries,
    Genre,
    Series,
    Flat,
}

impl Organisation {
    pub fn template(self) -> &'static str {
        match self {
            Self::Author => DEFAULT_TEMPLATE,
            Self::AuthorSeries => "{author}/[{series}/][{series_index} - ]{title}",
            Self::Genre => "{genre}/{author}/[{series} {series_index} - ]{title}",
            Self::Series => "[{series}/][{series_index} - ]{title}",
            Self::Flat => "[{author} - ]{title}",
        }
    }
}

/// What `{genre}` is for a book with no genre among its tags.
pub const NO_GENRE: &str = "Other";

/// The fields a template may use.
pub const FIELDS: [&str; 10] = [
    "title",
    "author",
    "authors",
    "series",
    "series_index",
    "genre",
    "publisher",
    "year",
    "language",
    "id",
];

/// The file format books are exported in. Comics stay CBZ either way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    /// Standard EPUB, which any reader and app opens.
    #[default]
    Epub,
    /// Kobo's KEPUB, converted as books sent to a Kobo are.
    Kepub,
}

/// Where the books go.
#[derive(Debug, Clone)]
pub enum Destination {
    /// Into one new ZIP archive at this path, with a manifest.
    Archive(PathBuf),
    /// Into this folder, with the template's subfolders made as needed.
    Folder(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// How books are named, folders separated by `/`.
    pub template: String,
    pub format: BookFormat,
    /// Settings to put in an archive's manifest. Ignored for a folder.
    pub settings: Option<BTreeMap<String, String>>,
}

/// Why nothing was exported.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Template(#[from] TemplateError),
    /// KEPUBs were asked for without a converter.
    #[error("KEPUB conversion isn't available")]
    NoKepubConverter,
    /// The destination or the temporary folder couldn't be made.
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("couldn't finish the archive: {0}")]
    Unfinished(#[source] ArchiveError),
}

/// Why one book wasn't exported.
#[derive(Debug, thiserror::Error)]
pub enum BookError {
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error(transparent)]
    Convert(#[from] parallax_convert::Error),
    /// Its folder couldn't be made.
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
}

/// Writing to the archive failed.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Manifest(#[from] serde_json::Error),
}

/// What's wrong with a naming template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("a {{ has no closing }}")]
    Unclosed,
    #[error("{{{0}}} isn't a field you can use")]
    UnknownField(String),
    #[error("use at least one field, such as {{title}}")]
    NoField,
}

type ExportResult<E> = Result<String, E>;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Exported {
    pub book_id: BookId,
    pub title: String,
    /// Where it went: a file path, or its name inside the archive.
    #[serde(serialize_with = "crate::wire::result")]
    #[cfg_attr(feature = "bindings", specta(type = ExportResult<String>))]
    pub result: ExportResult<BookError>,
}
const _: fn(Exported) -> ExportResult<BookError> = |outcome| outcome.result;

/// What an exported archive says about itself and its books.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub parallax: u32,
    #[serde(default)]
    pub exported_at: Option<Timestamp>,
    #[serde(default)]
    pub books: Vec<ManifestBook>,
    /// The exporting app's settings that differ from the defaults, when
    /// asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<BTreeMap<String, String>>,
}

/// One book's details, keyed by its file's path inside the archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestBook {
    pub file: String,
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub contributors: Option<Vec<Contributor>>,
    #[serde(default)]
    pub series: Option<String>,
    #[serde(default)]
    pub series_index: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub identifiers: Vec<Identifier>,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub direction: Option<Direction>,
}

impl ManifestBook {
    fn new(file: String, book: &Book) -> Self {
        Self {
            file,
            title: book.title.clone(),
            authors: book.authors.clone(),
            contributors: book.contributors.clone(),
            series: book.series.clone(),
            series_index: book.series_index.clone(),
            tags: book.tags.clone(),
            language: book.language.clone(),
            publisher: book.publisher.clone(),
            published: book.published.clone(),
            description: book.description.clone(),
            identifiers: book.identifiers.clone(),
            kind: Some(book.kind),
            direction: Some(book.direction),
        }
    }
}

/// A template with no fields, or with an unknown one, can't be used.
pub fn check_template(template: &str) -> Result<(), TemplateError> {
    let mut rest = template;
    let mut any = false;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let end = after.find('}').ok_or(TemplateError::Unclosed)?;
        let field = &after[..end];
        if !FIELDS.contains(&field) {
            return Err(TemplateError::UnknownField(field.to_owned()));
        }
        any = true;
        rest = &after[end + 1..];
    }
    if any {
        Ok(())
    } else {
        Err(TemplateError::NoField)
    }
}

/// The book's genre: its first tag that is a standard genre, preferring a
/// specific one over plain Fiction or Nonfiction.
pub fn genre(book: &Book) -> Option<&'static str> {
    let found: Vec<&'static str> = book
        .tags
        .iter()
        .filter_map(|t| genres::canonical(t))
        .collect();
    found
        .iter()
        .find(|g| !matches!(**g, "Fiction" | "Nonfiction"))
        .or_else(|| found.first())
        .copied()
}

fn field(book: &Book, name: &str) -> String {
    match name {
        "title" => book.title.clone(),
        "author" => book.authors.first().cloned().unwrap_or_default(),
        "authors" => book.authors.join(", "),
        "series" => book.series.clone().unwrap_or_default(),
        "series_index" => book.series_index.clone().unwrap_or_default(),
        "genre" => genre(book).unwrap_or(NO_GENRE).to_owned(),
        "publisher" => book.publisher.clone().unwrap_or_default(),
        "year" => book
            .published
            .as_deref()
            .and_then(|d| d.get(..4))
            .unwrap_or_default()
            .to_owned(),
        "language" => book.language.clone().unwrap_or_default(),
        "id" => book.id.to_string(),
        _ => String::new(),
    }
}

/// Fills in `{field}`s. Text in `[...]` is kept only when every field in it
/// has a value, so `[{series} {series_index} - ]` disappears for a book
/// outside a series.
fn fill(template: &str, book: &Book) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let name: String = chars.by_ref().take_while(|&c| c != '}').collect();
                out.push_str(&field(book, &name));
            }
            '[' => {
                let inner: String = chars.by_ref().take_while(|&c| c != ']').collect();
                let mut all = true;
                let mut part = String::new();
                let mut inner_chars = inner.chars();
                while let Some(c) = inner_chars.next() {
                    if c == '{' {
                        let name: String = inner_chars.by_ref().take_while(|&c| c != '}').collect();
                        let value = field(book, &name);
                        all &= !value.trim().is_empty();
                        part.push_str(&value);
                    } else {
                        part.push(c);
                    }
                }
                if all {
                    out.push_str(&part);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// One folder or file name, safe on macOS, Windows and a Kobo's FAT disk.
fn safe_component(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let short: String = trimmed.chars().take(120).collect();
    let short = short.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    if short.is_empty() {
        "Unknown".to_owned()
    } else {
        let mut safe = short.to_owned();
        parallax_paths::avoid_windows_reserved_name(&mut safe);
        safe
    }
}

/// The extension `book` is exported with in `format`, with its dot.
fn extension(book: &Book, format: BookFormat) -> &'static str {
    match (book.format, format) {
        (Format::Cbz, _) => ".cbz",
        (_, BookFormat::Epub) => ".epub",
        (_, BookFormat::Kepub) => ".kepub.epub",
    }
}

/// The relative path `book` is exported at under `template`, without its
/// extension.
fn relative_stem(template: &str, book: &Book) -> PathBuf {
    let filled = fill(template, book);
    let parts: Vec<String> = filled
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(safe_component)
        .collect();
    if parts.is_empty() {
        PathBuf::from(safe_component(&book.title))
    } else {
        parts.iter().collect()
    }
}

/// The relative path `book` is exported at under `template`, as an EPUB or
/// CBZ.
pub fn relative_path(template: &str, book: &Book) -> PathBuf {
    with_extension(
        &relative_stem(template, book),
        extension(book, BookFormat::Epub),
    )
}

fn with_extension(stem: &Path, ext: &str) -> PathBuf {
    let mut name = stem.as_os_str().to_owned();
    name.push(ext);
    PathBuf::from(name)
}

/// `stem` + `ext`, or with " (2)", " (3)"… before the extension, whichever
/// is not taken.
fn unique(stem: &Path, ext: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = with_extension(stem, ext);
    if !taken(&first) {
        return first;
    }
    (2..=u32::MAX)
        .map(|n| {
            let mut name = stem.as_os_str().to_owned();
            name.push(format!(" ({n}){ext}"));
            PathBuf::from(name)
        })
        .find(|p| !taken(p))
        .expect("some number is free")
}

/// A KEPUB conversion waiting to run, and what came of it.
struct Conversion {
    epub: PathBuf,
    out: PathBuf,
    result: Result<(), parallax_convert::Error>,
}

/// One book on its way out: where it's going, and how that went so far.
struct Job {
    book: Book,
    /// The final path in a folder, or the staged file for an archive.
    out: PathBuf,
    /// Its name inside an archive.
    name: PathBuf,
    result: Result<(), BookError>,
    conversion: Option<Conversion>,
}

/// How many books are prepared at a time: KEPUB conversions in a batch run
/// side by side, and an archive's staged books wait at most this many deep.
fn batch_size() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8))
}

/// Exports each book; one that fails doesn't stop the rest. `on_progress`
/// gets the index and title of each book as it starts. `converter` is needed
/// only for KEPUB, and converts several books at once. The library is only
/// needed to read each book as its turn comes.
pub fn export_books(
    library: &mut impl LibraryHandle,
    ids: &[BookId],
    options: &ExportOptions,
    destination: &Destination,
    converter: Option<&(dyn Converter + Sync)>,
    mut on_progress: impl FnMut(usize, &str),
) -> Result<Vec<Exported>, Error> {
    check_template(&options.template)?;
    if options.format == BookFormat::Kepub && converter.is_none() {
        return Err(Error::NoKepubConverter);
    }
    let work = tempfile::tempdir()?;
    let mut outcomes = Vec::new();
    // Names given out so far: books in a batch claim theirs before any is
    // written, so two can't take the same one.
    let mut claimed = HashSet::from([PathBuf::from(MANIFEST)]);
    let mut archive = match destination {
        Destination::Folder(root) => {
            fs::create_dir_all(root)?;
            None
        }
        Destination::Archive(path) => {
            // Written beside the destination and moved into place, so a
            // failed export never leaves half an archive under its name.
            let partial = path.with_extension("zip.partial");
            let file = File::create(&partial)?;
            let zip = zip::ZipWriter::new(BufWriter::with_capacity(COPY_BUFFER, file));
            let manifest = Manifest {
                parallax: MANIFEST_VERSION,
                exported_at: Some(Timestamp::rfc3339(chrono::Utc::now())),
                books: Vec::new(),
                settings: options.settings.clone().filter(|s| !s.is_empty()),
            };
            Some((partial, zip, manifest))
        }
    };

    // Which books these are, while earlier ones are written.
    let (keys, _hold) = library.with(|library| {
        let keys: Vec<_> = ids.iter().map(|&id| library.key(id)).collect();
        (keys, library.hold_ids())
    });
    for (batch, keys) in keys.chunks(batch_size()).enumerate() {
        let mut jobs = Vec::new();
        for (offset, key) in keys.iter().enumerate() {
            let id = key.id;
            let source = match library.with(|library| library.source_of(key)) {
                Ok(source) => source,
                Err(e) => {
                    outcomes.push(failed(id, e));
                    continue;
                }
            };
            let book = &source.book;
            on_progress(batch * batch_size() + offset, &book.title);
            let stem = relative_stem(&options.template, book);
            let ext = extension(book, options.format);
            let (out, name) = match destination {
                Destination::Folder(root) => {
                    let path = unique(&root.join(&stem), ext, |p| {
                        claimed.contains(p) || p.exists()
                    });
                    (path.clone(), path)
                }
                Destination::Archive(_) => {
                    let name = unique(&stem, ext, |p| claimed.contains(p));
                    (work.path().join(format!("{id}{ext}")), name)
                }
            };
            claimed.insert(name.clone());
            let mut job = Job {
                book: book.clone(),
                out,
                name,
                result: Ok(()),
                conversion: None,
            };
            job.result = job
                .out
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .map_err(Into::into);
            if job.result.is_ok() {
                let convert = options.format == BookFormat::Kepub && job.book.format != Format::Cbz;
                let target = if convert {
                    work.path().join(format!("{id}.epub"))
                } else {
                    job.out.clone()
                };
                job.result = source.export(&target, None).map_err(Into::into);
                if convert && job.result.is_ok() {
                    job.conversion = Some(Conversion {
                        epub: target,
                        out: job.out.clone(),
                        result: Ok(()),
                    });
                }
            }
            jobs.push(job);
        }

        // Conversions run side by side: each is a kepubify process.
        if let Some(converter) = converter {
            use rayon::prelude::*;
            jobs.par_iter_mut()
                .filter_map(|job| job.conversion.as_mut())
                .for_each(|c| {
                    c.result = converter.convert(&c.epub, &c.out);
                    let _ = fs::remove_file(&c.epub);
                });
        }

        for mut job in jobs {
            if let Some(conversion) = job.conversion.take() {
                job.result = conversion.result.map_err(Into::into);
            }
            let result = match &mut archive {
                None => job.result.map(|()| job.out.display().to_string()),
                Some((_, zip, manifest)) => {
                    let result = job.result.and_then(|()| {
                        let entry = job.name.to_string_lossy().replace('\\', "/");
                        add_to_archive(zip, &entry, &job.out)?;
                        Ok(entry)
                    });
                    let _ = fs::remove_file(&job.out);
                    if let Ok(entry) = &result {
                        manifest
                            .books
                            .push(ManifestBook::new(entry.clone(), &job.book));
                    }
                    result
                }
            };
            outcomes.push(Exported {
                book_id: job.book.id,
                title: job.book.title,
                result,
            });
        }
    }

    if let (Some((partial, mut zip, manifest)), Destination::Archive(path)) = (archive, destination)
    {
        let finish = write_manifest(&mut zip, &manifest)
            .and_then(|()| Ok(zip.finish()?))
            .and_then(|mut w| Ok(w.flush()?))
            .and_then(|()| Ok(fs::rename(&partial, path)?));
        if let Err(e) = finish {
            let _ = fs::remove_file(&partial);
            return Err(Error::Unfinished(e));
        }
    }
    Ok(outcomes)
}

fn add_to_archive(
    zip: &mut zip::ZipWriter<BufWriter<File>>,
    entry: &str,
    file: &Path,
) -> Result<(), ArchiveError> {
    zip.start_file(entry, book_options())?;
    copy_in_large_chunks(&mut File::open(file)?, zip)?;
    Ok(())
}

/// How much of a book is read and written at a time. Each write into the
/// archive has a fixed cost, so `io::copy`'s 8 KiB chunks made copying a
/// 466 MB comic take 4.6 s rather than 1 s.
const COPY_BUFFER: usize = 1024 * 1024;

fn copy_in_large_chunks(from: &mut impl Read, to: &mut impl Write) -> io::Result<u64> {
    let mut buffer = vec![0; COPY_BUFFER];
    let mut total = 0;
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => return Ok(total),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buffer[..read])?;
        total += read as u64;
    }
}

/// Books go in as they are. EPUBs, KEPUBs and CBZs are already ZIPs of
/// compressed text and images, so compressing them again saves about 1% and
/// takes most of the export's time: seconds for each large comic.
fn book_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .large_file(true)
        .compression_method(CompressionMethod::Stored)
}

/// The manifest is text, so it's compressed.
fn manifest_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
}

fn write_manifest(
    zip: &mut zip::ZipWriter<BufWriter<File>>,
    manifest: &Manifest,
) -> Result<(), ArchiveError> {
    zip.start_file(MANIFEST, manifest_options())?;
    Ok(serde_json::to_writer_pretty(&mut *zip, manifest)?)
}

/// The manifest of an archive Parallax exported, if `path` is a ZIP with a
/// readable one.
pub fn read_manifest(path: &Path) -> Option<Manifest> {
    let mut archive = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
    let file = archive.by_name(MANIFEST).ok()?;
    if file.size() > MANIFEST_MAX_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MANIFEST_MAX_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let manifest: Manifest = serde_json::from_str(&text).ok()?;
    (manifest.parallax >= 1).then_some(manifest)
}

/// Gives a book just imported from an exported archive what its EPUB
/// couldn't carry. Only fills what the library doesn't know yet.
pub fn restore_details(
    library: &mut Library,
    id: BookId,
    entry: &ManifestBook,
) -> parallax_library::Result<()> {
    let book = library.fill_details(
        id,
        &entry.identifiers,
        entry.publisher.as_deref(),
        entry.description.as_deref(),
        entry.language.as_deref(),
    )?;
    if book.format == Format::Cbz
        && let Some(kind @ (Kind::Comic | Kind::Manga)) = entry.kind
    {
        let direction = entry.direction.unwrap_or(book.direction);
        if (kind, direction) != (book.kind, book.direction) {
            library.set_comic_kind(id, kind, direction)?;
        }
    }
    Ok(())
}

fn failed(id: BookId, e: parallax_library::Error) -> Exported {
    Exported {
        book_id: id,
        title: format!("Book {id}"),
        result: Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_serialize_failures_as_their_message() {
        let exported = |result| Exported {
            book_id: BookId::new(7),
            title: "Dune".into(),
            result,
        };
        assert_eq!(
            serde_json::to_string(&exported(Err(parallax_library::Error::NotFound(
                BookId::new(7)
            )
            .into())))
            .unwrap(),
            r#"{"book_id":7,"title":"Dune","result":{"Err":"no book with id 7"}}"#
        );
        assert_eq!(
            serde_json::to_string(&exported(Ok("Dune.epub".into()))).unwrap(),
            r#"{"book_id":7,"title":"Dune","result":{"Ok":"Dune.epub"}}"#
        );
    }

    fn book() -> Book {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::open(dir.path()).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
        let parallax_library::ImportOutcome::Added { book, .. } = library.import(&fixture).unwrap()
        else {
            panic!();
        };
        book
    }

    #[test]
    fn templates_name_books_and_drop_empty_parts() {
        let mut b = book();
        b.title = "Red Seas: Under Red Skies".into();
        b.authors = vec!["Scott Lynch".into(), "Someone Else".into()];
        b.series = None;
        assert_eq!(
            relative_path(DEFAULT_TEMPLATE, &b),
            Path::new("Scott Lynch/Red Seas_ Under Red Skies.epub")
        );
        b.series = Some("Gentleman Bastard".into());
        b.series_index = Some("2".into());
        assert_eq!(
            relative_path(DEFAULT_TEMPLATE, &b),
            Path::new("Scott Lynch/Gentleman Bastard 2 - Red Seas_ Under Red Skies.epub")
        );
        b.authors.clear();
        assert_eq!(
            relative_path("{author}/{title}", &b),
            Path::new("Red Seas_ Under Red Skies.epub")
        );
        assert_eq!(
            relative_path("../{title}", &b),
            Path::new("Unknown/Red Seas_ Under Red Skies.epub")
        );
    }

    #[test]
    fn presets_organise_by_series_genre_and_nothing() {
        let mut b = book();
        b.title = "Leviathan Wakes".into();
        b.authors = vec!["James S. A. Corey".into()];
        b.series = Some("The Expanse".into());
        b.series_index = Some("1".into());
        b.tags = vec!["sci-fi".into(), "Fiction".into()];
        let path = |way: Organisation| relative_path(way.template(), &b);
        assert_eq!(
            path(Organisation::AuthorSeries),
            Path::new("James S. A. Corey/The Expanse/1 - Leviathan Wakes.epub")
        );
        assert_eq!(
            path(Organisation::Genre),
            Path::new("Science Fiction/James S. A. Corey/The Expanse 1 - Leviathan Wakes.epub")
        );
        assert_eq!(
            path(Organisation::Series),
            Path::new("The Expanse/1 - Leviathan Wakes.epub")
        );
        assert_eq!(
            path(Organisation::Flat),
            Path::new("James S. A. Corey - Leviathan Wakes.epub")
        );
        b.tags = vec!["Fiction".into()];
        assert_eq!(genre(&b), Some("Fiction"));
        b.tags.clear();
        assert!(relative_path(Organisation::Genre.template(), &b).starts_with(NO_GENRE));
        for way in [
            Organisation::Author,
            Organisation::AuthorSeries,
            Organisation::Genre,
            Organisation::Series,
            Organisation::Flat,
        ] {
            assert!(check_template(way.template()).is_ok(), "{way:?}");
        }
    }

    #[test]
    fn kepub_names_keep_their_double_extension_when_numbered() {
        let taken = |p: &Path| p == Path::new("Dune.kepub.epub");
        assert_eq!(
            unique(Path::new("Dune"), ".kepub.epub", taken),
            Path::new("Dune (2).kepub.epub")
        );
    }

    #[test]
    fn checks_templates() {
        assert!(check_template(DEFAULT_TEMPLATE).is_ok());
        assert!(check_template("{genre}/{title}").is_ok());
        for (template, error, text) in [
            (
                "books",
                TemplateError::NoField,
                "use at least one field, such as {title}",
            ),
            (
                "{name}",
                TemplateError::UnknownField("name".into()),
                "{name} isn't a field you can use",
            ),
            ("{title", TemplateError::Unclosed, "a { has no closing }"),
        ] {
            assert_eq!(check_template(template), Err(error.clone()));
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn safe_component_avoids_windows_reserved_names_and_trailing_dots() {
        for reserved in [
            "CON", "con", "Prn", "AUX", "NUL", "COM1", "com9", "LPT1", "lpt9",
        ] {
            let safe = safe_component(reserved);
            assert_eq!(safe, format!("{reserved}_"));
            assert!(!parallax_paths::is_windows_reserved_name(&safe));
        }

        assert_eq!(safe_component("NUL.txt"), "NUL_.txt");
        assert!(!parallax_paths::is_windows_reserved_name(&safe_component(
            "NUL.txt"
        )));
        assert_eq!(safe_component("aux.tar.gz"), "aux_.tar.gz");
        assert!(!parallax_paths::is_windows_reserved_name(&safe_component(
            "aux.tar.gz"
        )));
        assert_eq!(safe_component("CON .txt"), "CON _.txt");
        assert!(!parallax_paths::is_windows_reserved_name(&safe_component(
            "CON .txt"
        )));
        assert_eq!(safe_component("CON."), "CON_");

        assert_eq!(safe_component("COM0"), "COM0");
        assert_eq!(safe_component("LPT0"), "LPT0");
        assert_eq!(safe_component("COM10"), "COM10");
        assert_eq!(safe_component("Conan"), "Conan");

        let dot_at_limit = format!("{}.extra", "a".repeat(119));
        assert_eq!(safe_component(&dot_at_limit), "a".repeat(119));

        let spaces_and_dots_at_limit = format!("{} . .extra", "b".repeat(116));
        assert_eq!(safe_component(&spaces_and_dots_at_limit), "b".repeat(116));
    }
}
