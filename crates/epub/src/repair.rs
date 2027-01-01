//! Repairing links and pictures that point at files that aren't there.
//!
//! Three things can be put right from the book alone:
//! - a cover page whose picture was renamed or removed shows the book's
//!   declared cover instead (calibre replaces the cover file without updating
//!   the page that shows it);
//! - a link or picture with the wrong folder, case or extension gets the path
//!   of the one file it can mean (calibre's conversions leave page lists and
//!   landmarks relative to a folder the document no longer sits in);
//! - a link to a file the book doesn't have stops being a link, keeping its
//!   text.
//!
//! Only attribute values change, so a place or highlight saved in the book
//! still finds its text. The one exception is a navigation document outside
//! the reading order, where an entry that leads nowhere is left out, as EPUB
//! requires every entry to have a target. Repairs are worked out from the
//! stored original each time and applied to the copies that are read, sent
//! and exported, so the original stays as it was.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use roxmltree::{Document, Node};
use serde::Serialize;

use crate::{Result, is_clutter, open_zip, opf, read_entry, read_entry_bytes, resolve_href};

const XLINK: &str = "http://www.w3.org/1999/xlink";
/// Text a cover page may have besides its picture ("Cover", a title).
const COVER_PAGE_TEXT: usize = 60;
/// Broken references looked into in one book. Each is compared with every
/// file, so beyond this they are only counted.
const MAX_BROKEN: usize = 5000;
/// The most repaired text held in memory for one book.
const MAX_REPAIRED: usize = 256 << 20;

/// How many broken links and pictures can be put right, and how.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct RepairCounts {
    /// Cover pages that will show the book's cover again.
    pub covers: usize,
    /// Links and pictures pointed at the right file.
    pub paths: usize,
    /// Links to files the book doesn't have, kept as plain text.
    pub unlinked: usize,
    /// Pictures that aren't in the book, which nothing can bring back.
    pub remaining: usize,
}

impl RepairCounts {
    pub fn fixable(&self) -> usize {
        self.covers + self.paths + self.unlinked
    }
}

/// The repaired documents of a book, by zip entry name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repairs {
    pub documents: HashMap<String, String>,
    pub counts: RepairCounts,
    /// Distinct targets that can't be repaired (missing pictures or media).
    pub remaining: Vec<String>,
}

/// The link or picture an element points at, if it's one a reader would
/// notice. Missing stylesheets and page templates (common leftovers of old
/// conversions) can't be fixed here and readers ignore them.
pub(crate) fn target<'a, 'input>(
    node: Node<'a, 'input>,
) -> Option<roxmltree::Attribute<'a, 'input>> {
    let plain = |name: &str| {
        node.attributes()
            .find(|a| a.namespace().is_none() && a.name() == name)
    };
    match node.tag_name().name() {
        "a" | "area" => plain("href"),
        "img" | "source" | "audio" | "video" => plain("src"),
        "image" => node
            .attributes()
            .find(|a| a.namespace() == Some(XLINK) && a.name() == "href")
            .or_else(|| plain("href")),
        _ => None,
    }
}

/// Whether `value` names a file in the book, rather than a place in the same
/// document or something on the web.
pub(crate) fn is_internal(value: &str) -> bool {
    !(value.is_empty() || value.starts_with('#') || value.contains(':'))
}

pub(crate) fn parse(text: &str) -> Option<Document<'_>> {
    crate::xml::parse_with_dtd(text).ok()
}

/// Works out the repairs for the book at `path`, without changing it.
/// Documents that aren't well-formed are left alone rather than guessed at.
pub fn repairs(path: &Path) -> Result<Repairs> {
    let mut zip = open_zip(path)?;
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index_raw(i).ok()?.name().ok()?.into_owned()))
        .filter(|n| !n.ends_with('/'))
        .collect();
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container)?;
    let opf_text = read_entry(&mut zip, &opf_path)?;
    let book = BookMap::read(&opf_path, &opf_text, &names)?;

    let mut out = Repairs::default();
    let mut repaired = 0;
    for name in &book.documents {
        if repaired > MAX_REPAIRED {
            break;
        }
        let Ok(bytes) = read_entry_bytes(&mut zip, name) else {
            continue;
        };
        // Written back as UTF-8, so anything else is left as it is.
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if let Some(fixed) = book.repair_document(name, &text, &mut out.counts, &mut out.remaining)
        {
            repaired += fixed.len();
            out.documents.insert(name.clone(), fixed);
        }
    }
    Ok(out)
}

/// What the package document says about a book's files.
struct BookMap<'a> {
    present: HashSet<&'a str>,
    /// Entries by lower-case file name.
    by_name: BTreeMap<String, Vec<&'a str>>,
    documents: Vec<String>,
    listed: HashSet<String>,
    images: HashSet<String>,
    spine: Vec<String>,
    /// The declared cover picture, when it's in the book.
    cover: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Document,
    Image,
    Other,
}

enum Edit {
    Replace(Range<usize>, String),
    Cut(Range<usize>),
}

impl<'a> BookMap<'a> {
    fn read(opf_path: &str, opf_text: &str, names: &'a [String]) -> Result<Self> {
        let doc = crate::xml::parse_package(opf_text)
            .map_err(|e| crate::Error::Invalid(format!("{opf_path}: {e}")))?;
        let present: HashSet<&str> = names.iter().map(String::as_str).collect();
        let mut by_name: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for name in names {
            if !is_clutter(name) && !name.starts_with("META-INF/") {
                by_name
                    .entry(file_name(name).to_lowercase())
                    .or_default()
                    .push(name);
            }
        }
        let mut items: HashMap<&str, String> = HashMap::new();
        let mut documents = Vec::new();
        let mut listed = HashSet::new();
        let mut images = HashSet::new();
        for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
            let Some(href) = item.attribute("href").filter(|h| !h.contains("://")) else {
                continue;
            };
            let name = resolve_href(opf_path, href);
            if let Some(id) = item.attribute("id") {
                items.insert(id, name.clone());
            }
            let media = item.attribute("media-type").unwrap_or_default();
            if matches!(media, "application/xhtml+xml" | "text/html") {
                if listed.insert(name.clone()) {
                    documents.push(name);
                }
            } else if media.starts_with("image/") {
                images.insert(name);
            }
        }
        let spine = doc
            .descendants()
            .filter(|n| n.tag_name().name() == "itemref")
            .filter_map(|n| items.get(n.attribute("idref")?).cloned())
            .collect();
        let cover = opf::cover_item(&doc)
            .map(|(href, _)| resolve_href(opf_path, &href))
            .filter(|name| present.contains(name.as_str()));
        Ok(Self {
            present,
            by_name,
            documents,
            listed,
            images,
            spine,
            cover,
        })
    }

    fn kind(&self, name: &str) -> Kind {
        let lower = name.to_lowercase();
        let ends = |list: &[&str]| list.iter().any(|e| lower.ends_with(e));
        if self.listed.contains(name) || ends(&[".xhtml", ".html", ".htm"]) {
            Kind::Document
        } else if self.images.contains(name)
            || ends(&[".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg"])
        {
            Kind::Image
        } else {
            Kind::Other
        }
    }

    /// The one file a broken `target` can mean: the one with its name, or
    /// failing that its name with another extension. Of several, the one
    /// whose folders match furthest, unless two match equally.
    fn intended(&self, target: &str) -> Option<&'a str> {
        let file = file_name(target).to_lowercase();
        if file.is_empty() {
            return None;
        }
        let kind = self.kind(target);
        let named: Vec<&str> = self.by_name.get(&file).cloned().unwrap_or_default();
        let candidates = if named.is_empty() && kind != Kind::Other {
            self.by_name
                .iter()
                .filter(|(name, _)| stem(name) == stem(&file))
                .flat_map(|(_, entries)| entries)
                .copied()
                .filter(|entry| self.kind(entry) == kind)
                .collect()
        } else {
            named
        };
        let shared = |entry: &str| {
            entry
                .to_lowercase()
                .rsplit('/')
                .zip(target.to_lowercase().rsplit('/'))
                .skip(1)
                .take_while(|(a, b)| a == b)
                .count()
        };
        let best = candidates.iter().map(|c| shared(c)).max()?;
        let mut matching = candidates.into_iter().filter(|c| shared(c) == best);
        let found = matching.next()?;
        matching.next().is_none().then_some(found)
    }

    fn repair_document(
        &self,
        name: &str,
        text: &str,
        counts: &mut RepairCounts,
        remaining: &mut Vec<String>,
    ) -> Option<String> {
        let source = text.trim_start_matches('\u{feff}');
        let doc = parse(source)?;
        let mut edits = Vec::new();
        let mut dead_entries = Vec::new();
        let one_picture = count_pictures(body_of(&doc)) == 1;
        for node in doc.descendants().filter(Node::is_element) {
            let Some(attribute) = target(node) else {
                continue;
            };
            let value = attribute.value().trim();
            if !is_internal(value) {
                continue;
            }
            let resolved = resolve_href(name, value);
            if self.present.contains(resolved.as_str()) {
                continue;
            }
            if counts.fixable() + counts.remaining >= MAX_BROKEN {
                counts.remaining += 1;
                continue;
            }
            let link = matches!(node.tag_name().name(), "a" | "area");
            let picture = matches!(node.tag_name().name(), "img" | "image");
            let point_at = |entry: &str| {
                let fragment = value.find('#').map_or("", |i| &value[i..]);
                Edit::Replace(
                    attribute.range_value(),
                    format!("{}{}", relative_href(name, entry), escape(fragment)),
                )
            };
            if let Some(entry) = self.intended(&resolved) {
                edits.push(point_at(entry));
                counts.paths += 1;
            } else if let Some(cover) = self.cover.as_deref().filter(|_| {
                picture && one_picture && self.is_cover_page(name, &doc, node, &resolved)
            }) {
                edits.push(point_at(cover));
                counts.covers += 1;
            } else if link && value.to_ascii_lowercase().starts_with("www.") {
                edits.push(Edit::Replace(
                    attribute.range_value(),
                    format!("http://{}", escape(value)),
                ));
                counts.paths += 1;
            } else if link {
                if let Some(entry) = self.removable_entry(name, node) {
                    dead_entries.push(entry);
                }
                edits.push(Edit::Cut(with_space_before(source, attribute.range())));
                counts.unlinked += 1;
            } else {
                counts.remaining += 1;
                if !remaining.iter().any(|r| r == value) {
                    remaining.push(value.to_owned());
                }
            }
        }
        if edits.is_empty() {
            return None;
        }
        edits.extend(entries_to_drop(&dead_entries).map(Edit::Cut));
        let offset = text.len() - source.len();
        Some(format!("{}{}", &text[..offset], apply(source, edits)))
    }

    /// Whether `picture` is all a page has, on a page that's there to show
    /// the cover.
    fn is_cover_page(&self, name: &str, doc: &Document, picture: Node, target: &str) -> bool {
        let body = body_of(doc);
        let words: usize = body
            .descendants()
            .filter(Node::is_text)
            .filter(|n| {
                !n.ancestors()
                    .any(|a| matches!(a.tag_name().name(), "style" | "script" | "title" | "desc"))
            })
            .map(|n| n.text().unwrap_or_default().trim().chars().count())
            .sum();
        if words > COVER_PAGE_TEXT {
            return false;
        }
        let declared = body
            .descendants()
            .chain(std::iter::once(body))
            .flat_map(|n| n.attributes())
            .filter(|a| a.name() == "type")
            .any(|a| a.value().split_whitespace().any(|t| t == "cover"));
        let alt = picture
            .attribute("alt")
            .is_some_and(|a| a.trim().to_lowercase().starts_with("cover"));
        declared
            || alt
            || names_cover(file_name(name))
            || names_cover(file_name(target))
            || self.spine.first().is_some_and(|first| first == name)
    }

    /// The list item of a navigation entry that can be left out: one with
    /// nothing under it, in a document readers don't page through.
    fn removable_entry<'d, 'input>(
        &self,
        name: &str,
        link: Node<'d, 'input>,
    ) -> Option<Node<'d, 'input>> {
        if self.spine.iter().any(|s| s == name) {
            return None;
        }
        let item = link.parent().filter(|p| p.tag_name().name() == "li")?;
        let in_nav = item.ancestors().any(|a| a.tag_name().name() == "nav");
        let alone = item.children().filter(Node::is_element).count() == 1;
        (in_nav && alone).then_some(item)
    }
}

fn body_of<'a, 'input>(doc: &'a Document<'input>) -> Node<'a, 'input> {
    let root = doc.root_element();
    root.descendants()
        .find(|n| n.tag_name().name() == "body")
        .unwrap_or(root)
}

fn count_pictures(body: Node) -> usize {
    body.descendants()
        .filter(|n| matches!(n.tag_name().name(), "img" | "image"))
        .count()
}

/// Ranges of dead navigation entries, keeping those whose list would be left
/// empty, which isn't allowed either.
fn entries_to_drop<'a>(entries: &'a [Node<'a, 'a>]) -> impl Iterator<Item = Range<usize>> + 'a {
    let dead: HashSet<_> = entries.iter().map(Node::id).collect();
    entries
        .iter()
        .filter(move |item| {
            item.parent().is_some_and(|list| {
                list.children()
                    .filter(Node::is_element)
                    .any(|other| !dead.contains(&other.id()))
            })
        })
        .map(Node::range)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// Names publishers give cover pages and their pictures: "cover",
/// "Brow_9780345539823_epub_cvi_r1" (cover image) and the bare ISBN.
fn names_cover(file: &str) -> bool {
    let name = stem(file).to_lowercase();
    let bytes = name.as_bytes();
    let isbn = matches!(bytes.len(), 10 | 13)
        && bytes[..bytes.len() - 1].iter().all(u8::is_ascii_digit)
        && (bytes[bytes.len() - 1].is_ascii_digit() || (bytes.len() == 10 && bytes[9] == b'x'));
    isbn || name.contains("cover")
        || name
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| matches!(part, "cvi" | "cvr" | "cov"))
}

/// `entry` as a link from the document `from`, percent-encoded.
fn relative_href(from: &str, entry: &str) -> String {
    let mut folders: Vec<&str> = from.split('/').collect();
    folders.pop();
    let parts: Vec<&str> = entry.split('/').collect();
    let shared = folders
        .iter()
        .zip(&parts[..parts.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let mut href = "../".repeat(folders.len() - shared);
    for (i, part) in parts[shared..].iter().enumerate() {
        if i > 0 {
            href.push('/');
        }
        for byte in part.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                href.push(char::from(byte));
            } else {
                href.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    href
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn with_space_before(text: &str, range: Range<usize>) -> Range<usize> {
    text[..range.start].trim_end().len()..range.end
}

/// Makes `edits`, ignoring any inside an earlier, larger one.
fn apply(text: &str, mut edits: Vec<Edit>) -> String {
    let range = |edit: &Edit| match edit {
        Edit::Replace(range, _) | Edit::Cut(range) => range.clone(),
    };
    edits.sort_by_key(|e| (range(e).start, std::cmp::Reverse(range(e).end)));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        let range = range(&edit);
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        if let Edit::Replace(_, new) = &edit {
            out.push_str(new);
        }
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}
