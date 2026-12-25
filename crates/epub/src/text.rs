//! The words of a book, block by block, for searching inside it.
//!
//! This reads the stored original. Repairs (see [`crate::repairs`]) only change
//! links and pictures, and metadata edits live in the library rather than the
//! file, so what a reader shows has the same text.
//!
//! Documents are scanned leniently rather than parsed: a broken one still
//! yields its words, and nothing recurses, so hostile markup can't overflow.
//!
//! A book is handed over a document at a time, and every size it could use to
//! fill memory or a disk has a limit. Past one, the rest of the book is left
//! out; the limits are many times what real books reach.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use roxmltree::Node;
use zip::ZipArchive;

use crate::{Result, open_zip, opf, repair, resolve_href};

/// The most one document may unpack to; real ones are far smaller.
const MAX_DOCUMENT: u64 = 16 << 20;
/// The same for the files that only describe the book.
const MAX_PACKAGE: u64 = 4 << 20;
/// The most unpacked from one book in all, so a zip bomb can't hold the
/// indexer for long.
const MAX_UNPACKED: u64 = 256 << 20;
/// The most text, documents and blocks taken from one book.
const MAX_BOOK: usize = 16 << 20;
const MAX_SPINE: usize = 5_000;
const MAX_BLOCKS: usize = 200_000;
const MAX_TITLES: usize = 10_000;
/// Longer blocks are cut, so a result points somewhere useful.
const MAX_BLOCK: usize = 1_500;

/// One document of the reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSection {
    /// Its name inside the book, which is how a reader addresses it.
    pub href: String,
    /// The chapter it belongs to, from the table of contents.
    pub title: Option<String>,
    /// Its size in the file, the measure a reader divides a book by.
    pub size: u64,
    /// Outside the reading order, so it takes no share of the book's length.
    pub linear: bool,
    /// Paragraphs, headings and the like, with their spacing tidied.
    pub blocks: Vec<String>,
}

/// The text of the book at `path`, in reading order. A book made of pictures
/// has sections with no blocks. A document that can't be read is left empty.
pub fn text(path: &Path) -> Result<Vec<TextSection>> {
    let mut sections = Vec::new();
    each_section(path, |section| sections.push(section))?;
    Ok(sections)
}

/// [`text`], a document at a time, so a caller need not hold the whole book.
pub fn each_section(path: &Path, mut section: impl FnMut(TextSection)) -> Result<()> {
    let mut zip = open_zip(path)?;
    let package = |zip: &mut ZipArchive<BufReader<File>>, name: &str| {
        document(zip, name, MAX_PACKAGE)
            .ok_or_else(|| crate::Error::Invalid(format!("{name} can't be read")))
    };
    let container = package(&mut zip, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container.0)?;
    let (opf_text, _) = package(&mut zip, &opf_path)?;
    let doc = repair::parse(&opf_text)
        .ok_or_else(|| crate::Error::Invalid(format!("{opf_path} can't be read")))?;
    let child = |name: &str| {
        doc.root_element()
            .children()
            .find(|n| n.tag_name().name() == name)
    };
    let manifest: Vec<Node> = child("manifest").map_or_default(|m| {
        m.children()
            .filter(|n| n.tag_name().name() == "item")
            .collect()
    });
    let by_id: HashMap<&str, Node> = manifest
        .iter()
        .filter_map(|item| Some((item.attribute("id")?, *item)))
        .collect();
    let spine = child("spine");
    let titles = contents(&mut zip, &opf_path, &manifest, spine, &by_id);

    let mut seen = HashSet::new();
    let (mut unpacked, mut taken, mut count) = (0u64, 0usize, 0usize);
    let mut chapter = None;
    for itemref in spine
        .iter()
        .flat_map(Node::children)
        .filter(Node::is_element)
        .take(MAX_SPINE)
    {
        let Some(href) = itemref
            .attribute("idref")
            .and_then(|id| by_id.get(id))
            .and_then(|item| item.attribute("href"))
        else {
            continue;
        };
        let name = resolve_href(&opf_path, href);
        // A document listed twice is one place to a reader.
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(size) = zip.by_name(&name).ok().map(|e| e.size()) else {
            continue;
        };
        if let Some(title) = titles.get(&name) {
            chapter = Some(title.clone());
        }
        let mut found = Vec::new();
        if unpacked < MAX_UNPACKED
            && taken < MAX_BOOK
            && let Some((xhtml, bytes)) = document(&mut zip, &name, MAX_DOCUMENT)
        {
            unpacked += bytes;
            found = blocks(&xhtml);
            found.truncate(MAX_BLOCKS - count);
        }
        count += found.len();
        taken += found.iter().map(String::len).sum::<usize>();
        section(TextSection {
            href: name,
            title: chapter.clone(),
            size,
            linear: itemref.attribute("linear") != Some("no"),
            blocks: found,
        });
    }
    Ok(())
}

/// The blocks of one document, by the `href` its [`TextSection`] has: the same
/// ones [`text`] gave for it, without reading the rest of the book.
pub fn section_text(path: &Path, href: &str) -> Result<Vec<String>> {
    let mut zip = open_zip(path)?;
    document(&mut zip, href, MAX_DOCUMENT)
        .map(|(xhtml, _)| {
            let mut found = blocks(&xhtml);
            found.truncate(MAX_BLOCKS);
            found
        })
        .ok_or_else(|| crate::Error::Invalid(format!("missing {href}")))
}

/// An entry's text, unpacking no more than `limit`, and the bytes it took.
fn document(
    zip: &mut ZipArchive<BufReader<File>>,
    name: &str,
    limit: u64,
) -> Option<(String, u64)> {
    let entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.take(limit).read_to_end(&mut bytes).ok()?;
    Some((decode(&bytes), bytes.len() as u64))
}

fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|&pair| unit(pair));
        char::decode_utf16(units)
            .map(|c| c.unwrap_or('\u{fffd}'))
            .collect()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Chapter titles by document, from the navigation document or else the NCX.
fn contents(
    zip: &mut ZipArchive<BufReader<File>>,
    opf_path: &str,
    manifest: &[Node],
    spine: Option<Node>,
    by_id: &HashMap<&str, Node>,
) -> HashMap<String, String> {
    let nav = manifest.iter().find(|item| {
        item.attribute("properties")
            .is_some_and(|p| p.split_whitespace().any(|p| p == "nav"))
    });
    let ncx = spine
        .and_then(|s| s.attribute("toc"))
        .and_then(|id| by_id.get(id));
    let mut titles = HashMap::new();
    for (item, is_nav) in [(nav, true), (ncx, false)] {
        let Some(href) = item.and_then(|item| item.attribute("href")) else {
            continue;
        };
        let path = resolve_href(opf_path, href);
        let Some((xml, _)) = document(zip, &path, MAX_PACKAGE) else {
            continue;
        };
        let Some(doc) = repair::parse(&xml) else {
            continue;
        };
        for (target, label) in entries(&doc, is_nav).into_iter().take(MAX_TITLES) {
            titles.entry(resolve_href(&path, target)).or_insert(label);
        }
        if !titles.is_empty() {
            break;
        }
    }
    titles
}

fn entries<'a>(doc: &'a roxmltree::Document, is_nav: bool) -> Vec<(&'a str, String)> {
    let label = |node: Node| {
        let text: String = node
            .descendants()
            // A label is a few words; more is a hostile book.
            .take(200)
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then(|| text.chars().take(200).collect::<String>())
    };
    if is_nav {
        let toc = doc.descendants().find(|n| {
            n.tag_name().name() == "nav"
                && n.attributes()
                    .any(|a| a.name() == "type" && a.value().split_whitespace().any(|v| v == "toc"))
        });
        toc.into_iter()
            .flat_map(|toc| toc.descendants())
            .filter(|n| n.tag_name().name() == "a")
            .filter_map(|a| Some((a.attribute("href")?, label(a)?)))
            .collect()
    } else {
        doc.descendants()
            .filter(|n| n.tag_name().name() == "navPoint")
            .filter_map(|point| {
                let named = |name| point.children().find(|n| n.tag_name().name() == name);
                Some((
                    named("content")?.attribute("src")?,
                    label(named("navLabel")?)?,
                ))
            })
            .collect()
    }
}

/// Elements that end one block of text and start the next.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "figcaption"
            | "figure"
            | "footer"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

/// The position just past the tag that starts at `from`, minding quotes.
fn tag_end(markup: &[u8], from: usize) -> usize {
    let mut quote = None;
    let mut last = 0;
    for (i, &byte) in markup.iter().enumerate().skip(from) {
        match quote {
            Some(q) => {
                if byte == q {
                    quote = None;
                }
            }
            // Quotes only open an attribute's value.
            None if (byte == b'"' || byte == b'\'') && last == b'=' => quote = Some(byte),
            None if byte == b'>' => return i + 1,
            None => {}
        }
        if !byte.is_ascii_whitespace() {
            last = byte;
        }
    }
    markup.len()
}

fn find_from(text: &str, from: usize, needle: &str) -> usize {
    text[from..]
        .find(needle)
        .map_or(text.len(), |i| from + i + needle.len())
}

#[derive(Default)]
struct Blocks {
    done: Vec<String>,
    current: String,
    length: usize,
    space: bool,
}

impl Blocks {
    fn push(&mut self, c: char) {
        // Invisible characters: soft hyphens, zero-width spaces, byte marks.
        if matches!(c, '\u{ad}' | '\u{200b}' | '\u{feff}') {
            return;
        }
        if c.is_whitespace() || c.is_control() {
            self.space = true;
            return;
        }
        if self.space && !self.current.is_empty() {
            if self.length >= MAX_BLOCK {
                self.end();
            } else {
                self.current.push(' ');
                self.length += 1;
            }
        }
        self.space = false;
        self.current.push(c);
        self.length += 1;
        // Text without spaces is cut wherever it has grown too long.
        if self.length >= MAX_BLOCK * 2 {
            self.end();
        }
    }

    fn text(&mut self, mut text: &str) {
        while let Some(at) = text.find('&') {
            text[..at].chars().for_each(|c| self.push(c));
            text = &text[at..];
            let used = if let Some((c, used)) = numbered(text) {
                self.push(c);
                used
            } else if let Some((named, used)) = named(text) {
                named.chars().for_each(|c| self.push(c));
                used
            } else {
                self.push('&');
                1
            };
            text = &text[used..];
        }
        text.chars().for_each(|c| self.push(c));
    }

    fn end(&mut self) {
        if !self.current.is_empty() {
            self.done.push(std::mem::take(&mut self.current));
        }
        self.length = 0;
        self.space = false;
    }
}

/// The blocks of text in an XHTML or HTML document, leaving out what a reader
/// doesn't show as words: the head, scripts, styles and ruby readings.
fn blocks(markup: &str) -> Vec<String> {
    let bytes = markup.as_bytes();
    let mut out = Blocks::default();
    // Inside an element whose text isn't shown.
    let mut skipping: Option<&'static str> = None;
    let mut at = 0;
    while at < bytes.len() {
        let Some(open) = markup[at..].find('<').map(|i| at + i) else {
            if skipping.is_none() {
                out.text(&markup[at..]);
            }
            break;
        };
        if skipping.is_none() {
            out.text(&markup[at..open]);
        }
        let rest = &markup[open..];
        if rest.starts_with("<!--") {
            at = find_from(markup, open + 4, "-->");
        } else if rest.starts_with("<![CDATA[") {
            let end = find_from(markup, open + 9, "]]>");
            let inner = &markup[open + 9..end];
            if skipping.is_none() {
                inner
                    .strip_suffix("]]>")
                    .unwrap_or(inner)
                    .chars()
                    .for_each(|c| out.push(c));
            }
            at = end;
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            at = tag_end(bytes, open + 2);
        } else {
            let closing = rest.starts_with("</");
            let start = open + if closing { 2 } else { 1 };
            if !bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
                // A stray "<", which is just text.
                if skipping.is_none() {
                    out.push('<');
                }
                at = open + 1;
                continue;
            }
            let length = bytes[start..]
                .iter()
                .position(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>' | b'<'))
                .unwrap_or(bytes.len() - start);
            let full = &markup[start..start + length];
            let name = full.rsplit(':').next().unwrap_or(full).to_ascii_lowercase();
            at = tag_end(bytes, start + length);
            let empty = markup[..at].ends_with("/>");
            if let Some(skipped) = skipping {
                // A body ends a head that was never closed.
                if (closing && name == skipped) || (skipped == "head" && name == "body") {
                    skipping = None;
                }
            } else {
                if !closing && !empty {
                    skipping = ["head", "script", "style", "rt", "rp"]
                        .into_iter()
                        .find(|skip| *skip == name);
                }
                if is_block(&name) {
                    out.end();
                } else if name == "br" {
                    out.space = true;
                }
            }
        }
    }
    out.end();
    out.done
}

/// The name between the `&` at the start of `text` and its `;`, and the
/// length of both with it.
fn reference(text: &str) -> Option<(&str, usize)> {
    // HTML's longest name has 31 letters.
    let end = text.bytes().take(34).position(|b| b == b';')?;
    Some((&text[1..end], end + 1))
}

/// A numbered character reference.
fn numbered(text: &str) -> Option<(char, usize)> {
    let (name, used) = reference(text)?;
    let number = name.strip_prefix('#')?;
    let code = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    Some((windows_1252(char::from_u32(code.ok()?)?), used))
}

/// HTML reads references to the C1 controls as Windows-1252, as old books
/// mean them. The reader compares text the same way.
fn windows_1252(c: char) -> char {
    const TABLE: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}',
        '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}',
        '\u{178}',
    ];
    (c as usize)
        .checked_sub(0x80)
        .and_then(|i| TABLE.get(i))
        .copied()
        .unwrap_or(c)
}

/// A named reference: any of HTML's, which XHTML books use too.
fn named(text: &str) -> Option<(&'static str, usize)> {
    let (name, used) = reference(text)?;
    Some((quick_xml::escape::resolve_html5_entity(name)?, used))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn splits_text_into_blocks_as_a_reader_shows_it() {
        let markup = r#"<?xml version="1.0"?><!DOCTYPE html><html><head><title>no</title></head>
            <body><h1>Chapter&#160;one</h1>
            <p title="a > b">It was a <em>dark</em>&mdash;<br/>very dark &amp; stormy&nbsp;night.</p>
            <!-- <p>hidden</p> --><script>var x = "<p>no</p>";</script><style>p{}</style>
            <p><ruby>漢<rt>かん</rt></ruby>字 extra&shy;ordinary &#x1F600;<![CDATA[ 1 < 2 ]]></p></body></html>"#;
        assert_eq!(
            blocks(markup),
            [
                "Chapter one",
                "It was a dark\u{2014} very dark & stormy night.",
                "漢字 extraordinary 😀 1 < 2",
            ]
        );
    }

    #[test]
    fn broken_and_hostile_markup_still_gives_words() {
        assert_eq!(blocks("<p>a < b &nope; & c"), ["a < b &nope; & c"]);
        assert_eq!(blocks("<head><body><p>shown"), ["shown"]);
        assert_eq!(blocks("<p>one<p>two</div></p></p>"), ["one", "two"]);
        for markup in [
            "<",
            "</",
            "<!--",
            "<![CDATA[",
            "<p",
            "<p a='",
            "&",
            "&#xffffffff;",
            "<é>",
            "<a:",
        ] {
            let _ = blocks(markup);
        }
        let deep = "<div>".repeat(100_000) + "bottom";
        assert_eq!(blocks(&deep), ["bottom"]);
    }

    #[test]
    fn long_blocks_are_cut_at_spaces() {
        let long = format!("<p>{}</p>", "word ".repeat(1_000));
        let cut = blocks(&long);
        assert!(cut.len() > 1);
        assert!(cut.iter().all(|b| b.chars().count() <= MAX_BLOCK + 5));
        assert!(
            cut.iter()
                .all(|b| b.starts_with("word") && b.ends_with("word"))
        );
        let unbroken = format!("<p>{}</p>", "字".repeat(10_000));
        assert!(
            blocks(&unbroken)
                .iter()
                .all(|b| b.chars().count() <= MAX_BLOCK * 2)
        );
    }

    #[test]
    fn reads_the_reading_order_with_chapter_titles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for (name, body) in [
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#,
            ),
            (
                "OPS/book.opf",
                r#"<package><manifest><item id="nav" href="nav.xhtml" properties="nav"/><item id="a" href="text/a%20b.xhtml"/><item id="b" href="text/c.xhtml"/><item id="n" href="text/n.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref idref="n" linear="no"/><itemref idref="gone"/></spine></package>"#,
            ),
            (
                "OPS/nav.xhtml",
                r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="text/a%20b.xhtml#top"> The  start </a></li></ol></nav></body></html>"#,
            ),
            ("OPS/text/a b.xhtml", "<p>first</p>"),
            ("OPS/text/c.xhtml", "<p>second</p>"),
            ("OPS/text/n.xhtml", "<p>note</p>"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let sections = text(&path).unwrap();
        assert_eq!(
            section_text(&path, "OPS/text/a b.xhtml").unwrap(),
            sections[0].blocks
        );
        let shown: Vec<_> = sections
            .iter()
            .map(|s| (s.href.as_str(), s.title.as_deref(), s.linear, &s.blocks[..]))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "OPS/text/a b.xhtml",
                    Some("The start"),
                    true,
                    &["first".to_owned()][..]
                ),
                (
                    "OPS/text/c.xhtml",
                    Some("The start"),
                    true,
                    &["second".to_owned()][..]
                ),
                (
                    "OPS/text/n.xhtml",
                    Some("The start"),
                    false,
                    &["note".to_owned()][..]
                ),
            ]
        );
    }

    /// A book whose spine and documents are as given.
    fn book(dir: &Path, spine: &str, documents: &[(&str, &str)]) -> std::path::PathBuf {
        let path = dir.join("book.epub");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let items: String = documents
            .iter()
            .map(|(name, _)| format!(r#"<item id="{name}" href="{name}.xhtml"/>"#))
            .collect();
        let mut put = |name: &str, body: &str| {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        put(
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
        );
        put(
            "book.opf",
            &format!("<package><manifest>{items}</manifest><spine>{spine}</spine></package>"),
        );
        for (name, body) in documents {
            put(&format!("{name}.xhtml"), body);
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn a_document_listed_again_is_read_once() {
        let dir = tempfile::tempdir().unwrap();
        let spine = r#"<itemref idref="a"/>"#.repeat(1_000);
        let path = book(dir.path(), &spine, &[("a", "<p>once</p>")]);
        assert_eq!(text(&path).unwrap().len(), 1);
    }

    #[test]
    fn a_book_too_big_to_be_real_is_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let names: Vec<String> = (0..6_000).map(|i| format!("d{i}")).collect();
        let spine: String = names
            .iter()
            .map(|n| format!(r#"<itemref idref="{n}"/>"#))
            .collect();
        let documents: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "<p>x</p>")).collect();
        let path = book(dir.path(), &spine, &documents);
        assert!(text(&path).unwrap().len() <= 5_000);

        let blocks = "<p>x</p>".repeat(300_000);
        let path = book(dir.path(), r#"<itemref idref="a"/>"#, &[("a", &blocks)]);
        let count: usize = text(&path).unwrap().iter().map(|s| s.blocks.len()).sum();
        assert!(count <= 200_000, "{count}");

        // Markup that unpacks to far more than it holds.
        let comment = format!("<!--{}--><p>x</p>", " ".repeat(15 << 20));
        let names: Vec<String> = (0..24).map(|i| format!("d{i}")).collect();
        let spine: String = names
            .iter()
            .map(|n| format!(r#"<itemref idref="{n}"/>"#))
            .collect();
        let documents: Vec<(&str, &str)> = names
            .iter()
            .map(|n| (n.as_str(), comment.as_str()))
            .collect();
        let path = book(dir.path(), &spine, &documents);
        let read = text(&path)
            .unwrap()
            .iter()
            .filter(|s| !s.blocks.is_empty())
            .count();
        assert!(read < 24, "{read}");
    }

    #[test]
    fn entities_read_as_a_browser_reads_them() {
        assert_eq!(
            blocks("<p>&alefsym; &CounterClockwiseContourIntegral; don&#146;t &#x93;go&#x94;</p>"),
            ["\u{2135} \u{2233} don\u{2019}t \u{201c}go\u{201d}"]
        );
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(text(&path).is_err());
        assert!(section_text(&path, "a.xhtml").is_err());
    }
}
