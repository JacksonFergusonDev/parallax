//! How long a book is.
//!
//! EPUBs have no page count of their own, since pages depend on the reader's
//! screen and font. Some publishers include a list of the print edition's
//! pages, which is used when present; otherwise the count is estimated from
//! the words in the book.

use std::collections::HashMap;

use roxmltree::Document;
use serde::Serialize;

use crate::{Epub, Error, Result, has_drm, open_zip, read_entry, resolve_href};

/// Words on a printed page. The books in a real library that list their print
/// pages ran from 200 to 400, averaging about 300.
const WORDS_PER_PAGE: u64 = 300;
/// A page list shorter than this is a stub, not the print edition's pages.
const MIN_PAGE_LIST: u64 = 10;
/// A document with an image and fewer words than this is a page of pictures,
/// as in comics, which word counts would otherwise miss.
const MAX_IMAGE_PAGE_WORDS: u64 = 50;
/// The most text counted in one book. An archive can claim the same few
/// bytes as thousands of huge chapters.
const MAX_TEXT: usize = 256 << 20;

/// A book's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    pub words: u64,
    /// `None` when the book has neither text nor pictures.
    pub pages: Option<u64>,
    /// The pages were worked out from the words, not listed by the publisher.
    pub pages_estimated: bool,
}

/// Reading extent of one spine document, in reading order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SectionExtent {
    /// Zip entry path relative to the archive root, matching foliate's section id.
    pub href: String,
    /// Words in the document's body (with CJK character pairs).
    pub words: u64,
    /// True when the section is an image-led or fixed-layout page.
    pub is_image_page: bool,
    /// False when the spine itemref sets `linear="no"` (such as endnotes).
    pub linear: bool,
}

impl Epub {
    /// Measures the book, reading every document in its spine.
    pub fn extent(&self) -> Result<Extent> {
        let (sections, listed) = self.measure_spine(true)?;
        let mut words = 0;
        let mut image_pages = 0;
        for section in &sections {
            words += section.words;
            image_pages += u64::from(section.is_image_page);
        }

        let estimate = (words + WORDS_PER_PAGE / 2) / WORDS_PER_PAGE + image_pages;
        Ok(Extent {
            words,
            pages: listed.or((words > 0 || image_pages > 0).then_some(estimate.max(1))),
            pages_estimated: listed.is_none(),
        })
    }

    /// Measures each spine document individually, in reading order, for
    /// chapter and whole-book remaining reading-time and page estimates.
    pub fn section_extents(&self) -> Result<Vec<SectionExtent>> {
        let (sections, _) = self.measure_spine(false)?;
        Ok(sections)
    }

    fn measure_spine(&self, include_navigation: bool) -> Result<(Vec<SectionExtent>, Option<u64>)> {
        if has_drm(&self.path)? {
            return Err(Error::Invalid("encrypted content".to_owned()));
        }
        let mut zip = open_zip(&self.path)?;
        Ok(measure_from_opf(
            &self.opf_path,
            &self.doc(),
            include_navigation,
            |entry_name| read_entry(&mut zip, entry_name).ok(),
        ))
    }
}

/// Measures each spine section using an arbitrary entry reader (used by both
/// [`Epub`] and [`crate::BookFile`] so an open reader avoids reopening the zip).
pub(crate) fn measure_from_opf(
    opf_path: &str,
    doc: &Document,
    include_navigation: bool,
    mut fetch: impl FnMut(&str) -> Option<String>,
) -> (Vec<SectionExtent>, Option<u64>) {
    let parts = Parts::of(doc);
    let mut left = MAX_TEXT;
    let mut read = |href: &str| {
        if left == 0 {
            return None;
        }
        let text = fetch(&resolve_href(opf_path, href))?;
        left = left.saturating_sub(text.len());
        Some(text)
    };

    // A chapter counts each time it's listed, but is only read once: a
    // spine can list one thousands of times.
    let mut scanned = HashMap::new();
    let mut sections = Vec::with_capacity(parts.spine.len());
    for item in &parts.spine {
        let resolved = resolve_href(opf_path, &item.href);
        if item.is_image_item {
            sections.push(SectionExtent {
                href: resolved,
                words: 0,
                is_image_page: true,
                linear: item.linear,
            });
            continue;
        }
        if !item.is_html {
            sections.push(SectionExtent {
                href: resolved,
                words: 0,
                is_image_page: false,
                linear: item.linear,
            });
            continue;
        }
        let doc = scanned
            .entry(item.href.as_str())
            .or_insert_with(|| read(&item.href).map(|text| scan(&text)));
        let (words, is_image_page) = match doc {
            Some(doc) => (doc.words, doc.has_image && doc.words < MAX_IMAGE_PAGE_WORDS),
            None => (0, false),
        };
        sections.push(SectionExtent {
            href: resolved,
            words,
            is_image_page,
            linear: item.linear,
        });
    }
    let listed = if include_navigation {
        parts
            .navigation
            .iter()
            .filter_map(|href| read(href))
            .map(|text| listed_pages(&text))
            .max()
            .filter(|n| *n >= MIN_PAGE_LIST)
    } else {
        None
    };

    (sections, listed)
}

struct SpinePart {
    href: String,
    linear: bool,
    is_html: bool,
    is_image_item: bool,
}

/// The hrefs that matter for measuring a book.
struct Parts {
    /// Content documents in reading order (1:1 with spine items that resolve to a manifest href).
    spine: Vec<SpinePart>,
    /// The EPUB3 navigation document and EPUB2 NCX, which can list pages.
    navigation: Vec<String>,
}

impl Parts {
    fn of(doc: &Document) -> Self {
        let items: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("item"))
            .collect();
        let mut by_id = HashMap::new();
        for item in &items {
            if let Some(id) = item.attribute("id") {
                by_id.entry(id).or_insert(item);
            }
        }
        let spine = doc
            .descendants()
            .filter(|n| n.has_tag_name("itemref"))
            .filter_map(|r| {
                let id = r.attribute("idref")?;
                let item = by_id.get(id)?;
                let href = item.attribute("href")?.to_owned();
                let media_type = item.attribute("media-type").unwrap_or("");
                let is_html = media_type.contains("html");
                let is_image_item = !is_html && media_type.starts_with("image/");
                let linear = r.attribute("linear") != Some("no");
                Some(SpinePart {
                    href,
                    linear,
                    is_html,
                    is_image_item,
                })
            })
            .collect();
        let navigation = items
            .iter()
            .filter(|i| {
                i.attribute("media-type") == Some("application/x-dtbncx+xml")
                    || i.attribute("properties")
                        .is_some_and(|p| p.split_whitespace().any(|p| p == "nav"))
            })
            .filter_map(|i| i.attribute("href"))
            // A book has one or two; don't read one file thousands of times.
            .take(8)
            .map(str::to_owned)
            .collect();
        Self { spine, navigation }
    }
}

/// Entries in a navigation document's page list. A text search, since these
/// files are too often not well-formed enough to parse.
fn listed_pages(text: &str) -> u64 {
    let ncx = text.matches("<pageTarget").count();
    let nav = text
        .split("<nav")
        .skip(1)
        .filter(|nav| {
            nav.split('>')
                .next()
                .is_some_and(|t| t.contains("page-list"))
        })
        .map(|nav| {
            let list = nav.split("</nav").next().unwrap_or(nav);
            list.matches("<li>").count() + list.matches("<li ").count()
        })
        .max()
        .unwrap_or(0);
    ncx.max(nav) as u64
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Scan {
    words: u64,
    has_image: bool,
}

/// Counts the words in an (X)HTML document's body. A scanner rather than a
/// parser, so that broken markup still gets counted.
fn scan(html: &str) -> Scan {
    let mut rest = html.find("<body").map_or(html, |i| &html[i..]);
    let mut result = Scan::default();
    let mut cjk = 0;
    while let Some(start) = rest.find('<') {
        count_text(&rest[..start], &mut result.words, &mut cjk);
        let tag = &rest[start + 1..];
        let end = if tag.starts_with("!--") {
            after(tag, "-->")
        } else if starts_with_tag(tag, "script") {
            after(tag, "</script")
        } else if starts_with_tag(tag, "style") {
            after(tag, "</style")
        } else {
            result.has_image |= ["img", "image", "svg"]
                .iter()
                .any(|name| starts_with_tag(tag, name));
            after(tag, ">")
        };
        rest = &tag[end..];
    }
    count_text(rest, &mut result.words, &mut cjk);
    // Chinese and Japanese don't space their words, which average two characters.
    result.words += cjk / 2;
    result
}

/// The offset just past `needle`, or the end of the text.
fn after(text: &str, needle: &str) -> usize {
    text.find(needle).map_or(text.len(), |i| i + needle.len())
}

fn starts_with_tag(tag: &str, name: &str) -> bool {
    tag.get(..name.len())
        .is_some_and(|t| t.eq_ignore_ascii_case(name))
        && !tag[name.len()..].starts_with(|c: char| c.is_alphanumeric())
}

fn count_text(text: &str, words: &mut u64, cjk: &mut u64) {
    for token in text.split_whitespace() {
        // A lone "&amp;" or "&#8212;" isn't a word.
        if token.starts_with('&') && token.ends_with(';') {
            continue;
        }
        let unspaced = token.chars().filter(|c| is_cjk(*c)).count() as u64;
        *cjk += unspaced;
        *words += u64::from(token.chars().any(|c| c.is_alphanumeric() && !is_cjk(c)));
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(html: &str) -> u64 {
        scan(html).words
    }

    #[test]
    fn counts_only_the_body_text() {
        let html = "<html><head><title>Not this</title></head>
            <body><!-- nor this --><style>p { color: red }</style>
            <script>nor(this)</script><p>Three <b>small</b> words</p></body></html>";
        assert_eq!(words(html), 3);
    }

    #[test]
    fn ignores_punctuation_and_entities() {
        assert_eq!(words("<body>Salt &amp; pepper — don’t stop</body>"), 4);
    }

    #[test]
    fn paragraphs_without_spaces_are_separate_words() {
        assert_eq!(words("<body><p>one</p><p>two</p></body>"), 2);
    }

    #[test]
    fn survives_broken_markup() {
        assert_eq!(words("no body at all <p>and an unclosed"), 7);
    }

    #[test]
    fn counts_unspaced_scripts_by_character_pairs() {
        assert_eq!(words("<body>吾輩は猫である</body>"), 3);
    }

    #[test]
    fn notices_images() {
        assert!(scan("<body><IMG src='a.jpg'/></body>").has_image);
        assert!(scan("<body><svg><image href='a'/></svg></body>").has_image);
        assert!(!scan("<body><imagery>text</imagery></body>").has_image);
    }

    #[test]
    fn counts_ncx_page_targets() {
        let ncx = "<ncx><pageList><pageTarget/><pageTarget/></pageList></ncx>";
        assert_eq!(listed_pages(ncx), 2);
    }

    #[test]
    fn counts_only_the_page_list_nav() {
        let nav = r#"<nav epub:type="toc"><ol><li>Chapter</li></ol></nav>
            <nav epub:type="page-list" hidden=""><ol><li><a>1</a></li><li id="p2"><a>2</a></li></ol></nav>"#;
        assert_eq!(listed_pages(nav), 2);
    }

    #[test]
    fn section_extents_measure_each_spine_section_including_images_and_nonlinear() {
        use std::fs::File;
        use std::io::Write;
        use zip::ZipWriter;
        use zip::write::SimpleFileOptions;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let opts = SimpleFileOptions::default();

        zip.start_file("META-INF/container.xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        )
        .unwrap();

        zip.start_file("OEBPS/content.opf", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata><manifest><item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/><item id="blank" href="blank.xhtml" media-type="application/xhtml+xml"/><item id="pic" href="map.xhtml" media-type="application/xhtml+xml"/><item id="notes" href="notes.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/><itemref idref="blank"/><itemref idref="pic"/><itemref idref="notes" linear="no"/></spine></package>"#,
        )
        .unwrap();

        zip.start_file("OEBPS/ch1.xhtml", opts).unwrap();
        zip.write_all(b"<html><body><p>One two three four five.</p></body></html>")
            .unwrap();
        zip.start_file("OEBPS/blank.xhtml", opts).unwrap();
        zip.write_all(b"<html><body></body></html>").unwrap();
        zip.start_file("OEBPS/map.xhtml", opts).unwrap();
        zip.write_all(b"<html><body><img src='m.png'/><p>Map caption</p></body></html>")
            .unwrap();
        zip.start_file("OEBPS/notes.xhtml", opts).unwrap();
        zip.write_all(b"<html><body><p>Endnote one two.</p></body></html>")
            .unwrap();
        zip.finish().unwrap();

        let epub = Epub::open(&path).unwrap();
        let sections = epub.section_extents().unwrap();
        assert_eq!(
            sections,
            vec![
                SectionExtent {
                    href: "OEBPS/ch1.xhtml".to_owned(),
                    words: 5,
                    is_image_page: false,
                    linear: true,
                },
                SectionExtent {
                    href: "OEBPS/blank.xhtml".to_owned(),
                    words: 0,
                    is_image_page: false,
                    linear: true,
                },
                SectionExtent {
                    href: "OEBPS/map.xhtml".to_owned(),
                    words: 2,
                    is_image_page: true,
                    linear: true,
                },
                SectionExtent {
                    href: "OEBPS/notes.xhtml".to_owned(),
                    words: 3,
                    is_image_page: false,
                    linear: false,
                },
            ]
        );
    }
}
