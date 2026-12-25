//! The words of a book, block by block, for searching inside it.
//!
//! This reads the stored original. Repairs (see [`crate::repairs`]) only change
//! links and pictures, and metadata edits live in the library rather than the
//! file, so what a reader shows has the same text.
//!
//! Documents are scanned leniently rather than parsed: a broken one still
//! yields its words, and nothing recurses, so hostile markup can't overflow.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use roxmltree::Node;
use zip::ZipArchive;

use crate::{Result, open_zip, opf, read_entry, repair, resolve_href};

/// The most one document may unpack to; real ones are far smaller.
const MAX_DOCUMENT: u64 = 32 * 1024 * 1024;
/// The most text taken from one book, so a zip bomb can't fill the disk.
const MAX_BOOK: usize = 64 * 1024 * 1024;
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
    let mut zip = open_zip(path)?;
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container)?;
    let opf_text = read_entry(&mut zip, &opf_path)?;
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

    let mut sections = Vec::new();
    let mut taken = 0usize;
    let mut chapter = None;
    for itemref in spine.iter().flat_map(Node::children) {
        let Some(href) = itemref
            .attribute("idref")
            .and_then(|id| by_id.get(id))
            .and_then(|item| item.attribute("href"))
        else {
            continue;
        };
        let name = resolve_href(&opf_path, href);
        let Some(size) = zip.by_name(&name).ok().map(|e| e.size()) else {
            continue;
        };
        if let Some(title) = titles.get(&name) {
            chapter = Some(title.clone());
        }
        let blocks = if taken < MAX_BOOK {
            document(&mut zip, &name).map_or_else(Vec::new, |xhtml| blocks(&xhtml))
        } else {
            Vec::new()
        };
        taken += blocks.iter().map(String::len).sum::<usize>();
        sections.push(TextSection {
            href: name,
            title: chapter.clone(),
            size,
            linear: itemref.attribute("linear") != Some("no"),
            blocks,
        });
    }
    Ok(sections)
}

/// The blocks of one document, by the `href` its [`TextSection`] has: the same
/// ones [`text`] gave for it, without reading the rest of the book.
pub fn section_text(path: &Path, href: &str) -> Result<Vec<String>> {
    let mut zip = open_zip(path)?;
    document(&mut zip, href)
        .map(|xhtml| blocks(&xhtml))
        .ok_or_else(|| crate::Error::Invalid(format!("missing {href}")))
}

fn document(zip: &mut ZipArchive<BufReader<File>>, name: &str) -> Option<String> {
    let entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.take(MAX_DOCUMENT).read_to_end(&mut bytes).ok()?;
    Some(decode(&bytes))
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
        let Some(xml) = document(zip, &path) else {
            continue;
        };
        let Some(doc) = repair::parse(&xml) else {
            continue;
        };
        for (target, label) in entries(&doc, is_nav) {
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
            let (c, used) = entity(text).unwrap_or(('&', 1));
            self.push(c);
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

/// The character an entity at the start of `text` stands for, and its length.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = &text[1..end];
    let c = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        char::from_u32(code.ok()?)?
    } else {
        named(name)?
    };
    Some((c, end + 1))
}

/// The named entities books use: XML's own, and HTML's Latin-1 and
/// punctuation ones, which turn up in XHTML too.
fn named(name: &str) -> Option<char> {
    // In code point order from U+00A0.
    const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy \
        reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 \
        frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml \
        Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave \
        Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil \
        egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde \
        ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
    let other = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "sbquo" => '\u{201a}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "bdquo" => '\u{201e}',
        "hellip" => '\u{2026}',
        "bull" => '\u{2022}',
        "lsaquo" => '\u{2039}',
        "rsaquo" => '\u{203a}',
        "trade" => '\u{2122}',
        "euro" => '\u{20ac}',
        "OElig" => '\u{152}',
        "oelig" => '\u{153}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        _ => {
            let at = LATIN.split_whitespace().position(|n| n == name)?;
            return char::from_u32(0xa0 + u32::try_from(at).ok()?);
        }
    };
    Some(other)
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

    #[test]
    fn a_broken_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(text(&path).is_err());
        assert!(section_text(&path, "a.xhtml").is_err());
    }
}
