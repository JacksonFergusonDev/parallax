//! Exporting highlights from the whole library: one file (Markdown, JSON or
//! CSV), or a folder with a Markdown file for each book, for Obsidian and
//! similar apps.
//!
//! Files are written beside their final name and moved into place, so an
//! export that fails or is cut off never leaves part of a file under that name.
//!
//! The folder export never overwrites what you've added. Each file carries a
//! checksum of everything else in it. A file is only replaced if the checksum
//! still matches, so it's exactly as Parallax wrote it. A file that was edited,
//! or that Parallax didn't write, stays as it is and the new export goes
//! beside it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use parallax_library::{Book, Highlight, HighlightColor, Source, is_page};
use parallax_types::{BookId, FileHash, Timestamp};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

/// A book and its highlights to export, in the order to write them
/// ([`Highlight::position`]).
#[derive(Debug)]
pub struct BookHighlights<'a> {
    pub book: &'a Book,
    pub highlights: Vec<&'a Highlight>,
}

/// `items` by book, books by title, each book's highlights by their position.
/// Highlights of books not in `books` are left out.
pub fn group<'a>(books: &'a [Book], items: &'a [Highlight]) -> Vec<BookHighlights<'a>> {
    let mut by_book: HashMap<BookId, Vec<&Highlight>> = HashMap::new();
    for item in items {
        by_book.entry(item.book_id).or_default().push(item);
    }
    let mut out: Vec<_> = books
        .iter()
        .filter_map(|book| {
            let mut highlights = by_book.remove(&book.id)?;
            highlights.sort_by(|a, b| a.position.cmp(&b.position).then(a.key.cmp(&b.key)));
            Some(BookHighlights { book, highlights })
        })
        .collect();
    out.sort_by_cached_key(|g| (g.book.title.to_lowercase(), g.book.id));
    out
}

/// Whether a word is a web address that apps turn into a link as it stands.
fn is_address(word: &str) -> bool {
    ["http://", "https://", "www."]
        .iter()
        .any(|start| word.starts_with(start))
}

/// Text as it is, not as Markdown or HTML: escapes what Markdown, Obsidian
/// included, would read as formatting, a link, a tag or a heading.
pub fn escape(text: &str) -> String {
    // A carriage return on its own ends a line in Markdown too.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        // Four leading spaces would make a code block.
        let line = line.trim_start();
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let mut at = 0;
        for word in line.split_inclusive(char::is_whitespace) {
            // A backslash before an underscore would become part of a link.
            let address = is_address(word);
            for c in word.chars() {
                let block = at == 0 && matches!(c, '-' | '+');
                let numbered = digits > 0 && at == digits && matches!(c, '.' | ')');
                let mark = matches!(
                    c,
                    '\\' | '`'
                        | '*'
                        | '_'
                        | '['
                        | ']'
                        | '<'
                        | '>'
                        | '#'
                        | '|'
                        | '~'
                        | '='
                        | '$'
                        | '%'
                        | '&'
                        | '^'
                ) && !(address && c == '_');
                if block || numbered || mark {
                    out.push('\\');
                }
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
    out
}

fn day(date: &str) -> &str {
    date.get(..10).unwrap_or(date)
}

/// "Kobo and Parallax".
pub fn sources_label(sources: &[Source]) -> String {
    let names: Vec<_> = sources.iter().map(|s| s.label()).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

fn entry(out: &mut String, h: &Highlight) {
    out.push('\n');
    if let Some(text) = &h.text {
        for line in escape(text).lines() {
            out.push_str(&format!("> {line}\n"));
        }
    }
    if let Some(note) = &h.note {
        if h.text.is_some() {
            out.push('\n');
        }
        out.push_str(&escape(note));
        out.push('\n');
    }
    let mut about = vec![sources_label(&h.sources)];
    if let Some(page) = h.chapter.as_deref().filter(|c| is_page(c)) {
        about.push(page.to_owned());
    }
    if let Some(date) = h.date() {
        about.push(day(date.as_str()).to_owned());
    }
    if h.on_device == Some(false) {
        about.push("removed from the device".to_owned());
    }
    out.push_str(&format!("\n*{}*\n", escape(&about.join(" · "))));
}

/// A book's highlights under chapter headings. Those with no chapter come
/// first, so that they aren't read as part of one.
fn chapters(out: &mut String, highlights: &[&Highlight], level: usize) {
    let heading = |h: &Highlight| h.chapter.clone().filter(|c| !is_page(c));
    let mut order: Vec<Option<String>> = vec![None];
    for h in highlights {
        let chapter = heading(h);
        if !order.contains(&chapter) {
            order.push(chapter);
        }
    }
    for chapter in order {
        let mut items = highlights
            .iter()
            .filter(|h| heading(h) == chapter)
            .peekable();
        if items.peek().is_none() {
            continue;
        }
        if let Some(title) = &chapter {
            out.push_str(&format!(
                "\n{} {}\n",
                "#".repeat(level),
                escape(&one_line(title))
            ));
        }
        for h in items {
            entry(out, h);
        }
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One Markdown file with every book in it.
pub fn markdown(groups: &[BookHighlights]) -> String {
    let mut out = "# Highlights and notes\n".to_owned();
    for g in groups {
        out.push_str(&format!("\n## {}\n", escape(&one_line(&g.book.title))));
        if !g.book.authors.is_empty() {
            out.push_str(&format!(
                "\n{}\n",
                escape(&one_line(&g.book.authors.join(", ")))
            ));
        }
        chapters(&mut out, &g.highlights, 3);
    }
    out
}

#[derive(Serialize)]
struct JsonBook<'a> {
    id: BookId,
    title: &'a str,
    authors: &'a [String],
    series: Option<&'a str>,
    series_index: Option<&'a str>,
    identifiers: &'a [parallax_epub::Identifier],
    highlights: &'a [&'a Highlight],
}

#[derive(Serialize)]
struct Json<'a> {
    books: Vec<JsonBook<'a>>,
}

pub fn json(groups: &[BookHighlights]) -> String {
    let books = groups
        .iter()
        .map(|g| JsonBook {
            id: g.book.id,
            title: &g.book.title,
            authors: &g.book.authors,
            series: g.book.series.as_deref(),
            series_index: g.book.series_index.as_deref(),
            identifiers: &g.book.identifiers,
            highlights: &g.highlights,
        })
        .collect();
    serde_json::to_string_pretty(&Json { books }).unwrap_or_default()
}

/// Spreadsheets run a cell that starts like a formula; a leading quote mark
/// makes it text.
fn cell(value: &str) -> String {
    if value.starts_with(['=', '+', '-', '@', '\t', '\r', '\n'])
        || value.starts_with(['\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}'])
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

/// A row per highlight. Starts with a byte order mark so Excel reads it as
/// UTF-8.
pub fn csv(groups: &[BookHighlights]) -> Result<String, ::csv::Error> {
    let mut writer = ::csv::WriterBuilder::new()
        .terminator(::csv::Terminator::CRLF)
        .from_writer("\u{feff}".as_bytes().to_vec());
    writer.write_record([
        "Title",
        "Authors",
        "Series",
        "Chapter",
        "Text",
        "Note",
        "Colour",
        "Source",
        "Created",
        "Modified",
        "Removed from device",
    ])?;
    for g in groups {
        let authors = g.book.authors.join("; ");
        for h in &g.highlights {
            let source = sources_label(&h.sources);
            let fields = [
                g.book.title.as_str(),
                &authors,
                g.book.series.as_deref().unwrap_or_default(),
                h.chapter.as_deref().unwrap_or_default(),
                h.text.as_deref().unwrap_or_default(),
                h.note.as_deref().unwrap_or_default(),
                h.color.map_or("", HighlightColor::as_str),
                &source,
                h.created.as_ref().map_or("", Timestamp::as_str),
                h.modified.as_ref().map_or("", Timestamp::as_str),
                if h.on_device == Some(false) {
                    "yes"
                } else {
                    ""
                },
            ];
            writer.write_record(fields.map(cell))?;
        }
    }
    let bytes = writer
        .into_inner()
        .map_err(|e| ::csv::Error::from(e.into_error()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The longest file name stem, in bytes, leaving room for a number.
const MAX_STEM: usize = 180;

/// A name that Windows, macOS, Linux and Obsidian all accept.
pub fn file_stem(book: &Book) -> String {
    let mut name = book.title.clone();
    if let Some(author) = book.authors.first() {
        name = format!("{name} - {author}");
    }
    let clean: String = name
        .chars()
        .map(|c| match c {
            // The last five break Obsidian's links.
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '#' | '^' | '[' | ']' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut stem = one_line(&clean);
    let mut end = stem.len().min(MAX_STEM);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    stem.truncate(end);
    // Windows drops trailing dots and spaces; a leading dot hides a file.
    let stem = stem
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return "Untitled".to_owned();
    }
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    let reserved = matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (device.starts_with("COM") || device.starts_with("LPT"))
        && device.chars().skip(3).count() == 1
        && device
            .chars()
            .nth(3)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'));
    if reserved {
        format!("_{stem}")
    } else {
        stem.to_owned()
    }
}

const BOOK_KEY: &str = "parallax_book: ";
const CHECKSUM_KEY: &str = "parallax_checksum: ";

fn checksum(content: &str) -> String {
    Sha256::digest(content.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A JSON string is also a YAML one.
fn yaml(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

/// A book's file: front matter, then its highlights. `id` names the book for
/// good, so the file is found again after a title change.
pub fn book_file(group: &BookHighlights, id: &str) -> String {
    let book = group.book;
    let mut front = format!("title: {}\n", yaml(&book.title));
    let authors: Vec<_> = book.authors.iter().map(|a| yaml(a)).collect();
    front.push_str(&format!("authors: [{}]\n", authors.join(", ")));
    if let Some(series) = &book.series {
        front.push_str(&format!("series: {}\n", yaml(series)));
    }
    if let Some(index) = &book.series_index {
        front.push_str(&format!("series_index: {}\n", yaml(index)));
    }
    if !book.identifiers.is_empty() {
        front.push_str("identifiers:\n");
        for i in &book.identifiers {
            let scheme = i.scheme.as_deref().unwrap_or("id");
            front.push_str(&format!(
                "  - {}\n",
                yaml(&format!("{}:{}", scheme.to_lowercase(), i.value))
            ));
        }
    }
    front.push_str(&format!("{BOOK_KEY}{}\n", yaml(id)));

    let mut body = format!("\n# {}\n", escape(&one_line(&book.title)));
    if !book.authors.is_empty() {
        body.push_str(&format!(
            "\n{}\n",
            escape(&one_line(&book.authors.join(", ")))
        ));
    }
    chapters(&mut body, &group.highlights, 2);

    let sum = checksum(&format!("---\n{front}---\n{body}"));
    format!("---\n{front}{CHECKSUM_KEY}{}\n---\n{body}", yaml(&sum))
}

/// `content` in a new file in `dir`, under a temporary name.
fn staged(dir: &Path, content: &str) -> io::Result<NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".parallax-").suffix(".tmp");
    // As any new file, rather than readable by you alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut file = builder.tempfile_in(dir)?;
    file.write_all(content.as_bytes())?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Writes `content` to `path` in one step, replacing what's there.
fn write_whole(path: &Path, content: &str) -> io::Result<()> {
    // Through a link, so that the link stays.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = staged(dir, content)?;
    if let Ok(meta) = fs::metadata(&path) {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.persist(&path).map_err(|e| e.error)?;
    Ok(())
}

/// What a Markdown file in the folder says about itself.
struct Existing {
    name: String,
    book: String,
    checksum: Option<String>,
    /// Still exactly as Parallax wrote it.
    untouched: bool,
    content: String,
}

/// Files bigger than this aren't one of ours.
const MAX_READ: u64 = 16 * 1024 * 1024;

fn front_value<'a>(front: &'a str, key: &str) -> Option<&'a str> {
    front
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .map(|v| v.trim().trim_matches(['"', '\'']))
}

fn read_existing(path: &Path, name: &str) -> Option<Existing> {
    if !name.to_lowercase().ends_with(".md") {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_READ {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    // Another editor may have added a byte order mark or changed line ends;
    // the file is still about that book, though no longer untouched.
    let plain = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (front, _) = plain.strip_prefix("---\n")?.split_once("\n---\n")?;
    let book = front_value(front, BOOK_KEY)?.to_owned();
    let recorded = front_value(front, CHECKSUM_KEY).map(str::to_owned);
    let untouched = recorded.as_ref().is_some_and(|sum| {
        let line = format!("{CHECKSUM_KEY}\"{sum}\"\n");
        content.contains(&line) && checksum(&content.replacen(&line, "", 1)) == *sum
    });
    Some(Existing {
        name: name.to_owned(),
        book,
        checksum: recorded,
        untouched,
        content,
    })
}

/// A file left alone, and where this export went instead.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Kept {
    pub file: String,
    pub written_as: String,
}

/// What a folder export did, by file name.
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FolderReport {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    /// Already up to date, or edited by you with nothing new to add.
    pub unchanged: Vec<String>,
    pub kept: Vec<Kept>,
}

struct Folder {
    dir: PathBuf,
    /// Every name in it, lower case, as macOS and Windows compare them.
    taken: HashSet<String>,
    existing: Vec<Existing>,
    /// Names of the files Parallax wrote, this time or before, lower case.
    ours: HashSet<String>,
}

impl Folder {
    fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut taken = HashSet::new();
        let mut existing = Vec::new();
        for item in fs::read_dir(dir)? {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            taken.insert(name.to_lowercase());
            existing.extend(read_existing(&item.path(), &name));
        }
        // The file without a number or suffix first.
        existing.sort_by(|a, b| (a.name.len(), &a.name).cmp(&(b.name.len(), &b.name)));
        let ours = existing.iter().map(|e| e.name.to_lowercase()).collect();
        Ok(Self {
            dir: dir.to_owned(),
            taken,
            existing,
            ours,
        })
    }

    /// Writes a new file named after `stem`, never over another; returns its
    /// name.
    fn create(&mut self, stem: &str, suffix: &str, content: &str) -> io::Result<String> {
        let mut file = staged(&self.dir, content)?;
        let mut n = 1u32;
        loop {
            let name = match (n, suffix) {
                (1, "") => format!("{stem}.md"),
                (_, "") => format!("{stem} ({n}).md"),
                (1, _) => format!("{stem} ({suffix}).md"),
                _ => format!("{stem} ({suffix} {n}).md"),
            };
            n += 1;
            if !self.taken.insert(name.to_lowercase()) {
                continue;
            }
            let path = self.dir.join(&name);
            match file.persist_noclobber(&path) {
                Ok(_) => {}
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
                    file = e.file;
                    continue;
                }
                // Some drives, such as exFAT ones, can't refuse to replace.
                // Nothing has the name, so a plain rename does.
                Err(e)
                    if fs::symlink_metadata(&path)
                        .is_err_and(|m| m.kind() == io::ErrorKind::NotFound) =>
                {
                    e.file.persist(&path).map_err(|e| e.error)?;
                }
                Err(e) => return Err(e.error),
            }
            self.ours.insert(name.to_lowercase());
            return Ok(name);
        }
    }

    /// Swaps a file for a new version of it in one step, unless it's no longer
    /// `before`: then it was edited while we worked, and stays.
    fn replace(&self, name: &str, before: &str, content: &str) -> io::Result<bool> {
        let path = self.dir.join(name);
        let file = staged(&self.dir, content)?;
        // Read last thing, to leave as little time as possible to miss an edit.
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || fs::read(&path)? != before.as_bytes() {
            return Ok(false);
        }
        file.as_file().set_permissions(meta.permissions())?;
        file.persist(&path).map_err(|e| e.error)?;
        Ok(true)
    }

    fn write(
        &mut self,
        stem: &str,
        id: &str,
        content: &str,
        report: &mut FolderReport,
    ) -> io::Result<()> {
        let new_sum = content
            .lines()
            .find_map(|l| l.strip_prefix(CHECKSUM_KEY))
            .map(|v| v.trim_matches('"'));
        let ours: Vec<&Existing> = self.existing.iter().filter(|e| e.book == id).collect();
        if let Some(same) = ours.iter().find(|e| e.content == content) {
            report.unchanged.push(same.name.clone());
            return Ok(());
        }
        for clean in ours.iter().filter(|e| e.untouched) {
            if self.replace(&clean.name, &clean.content, content)? {
                report.updated.push(clean.name.clone());
                return Ok(());
            }
        }
        // Edited, but made from the same highlights: there's nothing to add.
        if let Some(edited) = ours.iter().find(|e| e.checksum.as_deref() == new_sum) {
            report.unchanged.push(edited.name.clone());
            return Ok(());
        }
        if let Some(edited) = ours.first() {
            let file = edited.name.clone();
            let written_as = self.create(stem, "new export", content)?;
            report.kept.push(Kept { file, written_as });
            return Ok(());
        }
        let wanted = format!("{stem}.md");
        let clash = self.taken.contains(&wanted.to_lowercase());
        // Another book's export keeps its name; a file of yours is worth a
        // mention.
        let foreign = clash && !self.ours.contains(&wanted.to_lowercase());
        let written_as = self.create(stem, "", content)?;
        if foreign {
            report.kept.push(Kept {
                file: wanted,
                written_as: written_as.clone(),
            });
        } else {
            report.created.push(written_as);
        }
        Ok(())
    }
}

/// A folder export that stopped partway.
#[derive(Debug, thiserror::Error)]
#[error("{}{source}. {}", failed_at(.file.as_ref()), so_far(.written))]
pub struct FolderError {
    /// The file that couldn't be written; `None` if the folder couldn't be.
    pub file: Option<String>,
    /// What had been written by then.
    pub written: Box<FolderReport>,
    pub source: io::Error,
}

fn failed_at(file: Option<&String>) -> String {
    file.map_or_else(String::new, |f| format!("couldn't write {f}: "))
}

/// The files written before a failure, the first few by name.
fn so_far(report: &FolderReport) -> String {
    const NAMED: usize = 5;
    let written: Vec<&str> = report
        .created
        .iter()
        .chain(&report.updated)
        .map(String::as_str)
        .chain(report.kept.iter().map(|k| k.written_as.as_str()))
        .collect();
    match written.len() {
        0 => "Nothing was written".to_owned(),
        n if n <= NAMED => format!("Already written: {}", written.join(", ")),
        n => format!(
            "Already written: {} and {} more",
            written[..NAMED].join(", "),
            n - NAMED
        ),
    }
}

/// Writes a Markdown file for each book into `dir`, leaving alone anything
/// that was edited or that Parallax didn't write. `ids` gives each book's
/// lasting id ([`parallax_library::Library::file_hashes`]).
pub fn export_folder<S: std::hash::BuildHasher>(
    dir: &Path,
    groups: &[BookHighlights],
    ids: &HashMap<BookId, FileHash, S>,
) -> Result<FolderReport, FolderError> {
    let mut report = FolderReport::default();
    let mut folder = Folder::open(dir).map_err(|source| FolderError {
        file: None,
        written: Box::default(),
        source,
    })?;
    for g in groups {
        let id = ids.get(&g.book.id).map_or_else(
            || format!("book-{}", g.book.id),
            |h| h.as_str().chars().take(16).collect(),
        );
        let stem = file_stem(g.book);
        if let Err(source) = folder.write(&stem, &id, &book_file(g, &id), &mut report) {
            return Err(FolderError {
                file: Some(format!("{stem}.md")),
                written: Box::new(report),
                source,
            });
        }
    }
    Ok(report)
}

/// How to write highlights out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// A Markdown file for each book, in a folder.
    Folder,
    Markdown,
    Json,
    Csv,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Folder { path: PathBuf, source: FolderError },
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error("couldn't write CSV: {0}")]
    Csv(#[from] ::csv::Error),
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Exported {
    pub highlights: usize,
    pub books: usize,
    /// Set for a folder export.
    pub folder: Option<FolderReport>,
}

/// An export with everything it needs from the library, so that the library
/// isn't held while files are written.
#[derive(Debug)]
pub struct Job {
    format: Format,
    books: Vec<Book>,
    items: Vec<Highlight>,
    ids: HashMap<BookId, FileHash>,
}

/// Collects what to write. `items` are the highlights chosen: a file holds
/// just those. A folder gets a file for each of their books, holding all of
/// that book's highlights, so that a narrower choice never cuts a file down.
pub fn prepare(
    library: &parallax_library::Library,
    mut items: Vec<Highlight>,
    format: Format,
) -> Result<Job, Error> {
    let mut ids = HashMap::new();
    if format == Format::Folder {
        let chosen: HashSet<BookId> = items.iter().map(|h| h.book_id).collect();
        items = library.highlights()?;
        items.retain(|h| chosen.contains(&h.book_id));
        ids = library.file_hashes()?;
    }
    Ok(Job {
        format,
        books: library.books()?,
        items,
        ids,
    })
}

impl Job {
    /// Writes to `path`: a folder for [`Format::Folder`], otherwise a file,
    /// replacing it. With no highlights, nothing is written or replaced.
    pub fn write(self, path: &Path) -> Result<Exported, Error> {
        let groups = group(&self.books, &self.items);
        let done = |folder| Exported {
            highlights: groups.iter().map(|g| g.highlights.len()).sum(),
            books: groups.len(),
            folder,
        };
        if groups.is_empty() {
            return Ok(done(None));
        }
        let text = match self.format {
            Format::Folder => {
                let report =
                    export_folder(path, &groups, &self.ids).map_err(|source| Error::Folder {
                        path: path.to_owned(),
                        source,
                    })?;
                return Ok(done(Some(report)));
            }
            Format::Markdown => markdown(&groups),
            Format::Json => json(&groups),
            Format::Csv => csv(&groups)?,
        };
        write_whole(path, &text).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        Ok(done(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_made_during_the_export_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = |text: &str| {
            let front = "parallax_book: \"b\"\n";
            let body = format!("\n{text}\n");
            let sum = checksum(&format!("---\n{front}---\n{body}"));
            format!("---\n{front}{CHECKSUM_KEY}\"{sum}\"\n---\n{body}")
        };
        let path = dir.path().join("Book.md");
        fs::write(&path, file("first")).unwrap();
        let mut folder = Folder::open(dir.path()).unwrap();
        let mine = file("first") + "typed just now\n";
        fs::write(&path, &mine).unwrap();

        let mut report = FolderReport::default();
        folder
            .write("Book", "b", &file("second"), &mut report)
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), mine);
        assert_eq!(report.kept[0].written_as, "Book (new export).md");
    }
}
