//! Places in a book, moved between a Kobo and the desktop reader.
//!
//! A Kobo keeps its place in a KEPUB as a chapter and a `koboSpan` id
//! (`OEBPS/ch2.xhtml#kobo.3.1`, Nickel's `ChapterIDBookmarked`). The desktop
//! reader keeps an EPUB CFI into the library's plain EPUB, which has no spans.
//! Span ids from a fresh conversion can differ from the copy on the Kobo, so
//! the KEPUB read is always the Kobo's own, and the two are matched by the
//! text at the place, in the same chapter.
//!
//! CFIs follow the EPUB CFI spec as foliate-js writes them
//! (`vendor/foliate-js/epubcfi.js`): the spine step comes from the package
//! document, then even steps for element children from `<html>` down. They
//! point at the element holding the text, so the reader opens at the start of
//! its paragraph.

use std::collections::HashMap;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::{Error, Result, open_zip, opf, read_entry, resolve_href};

mod kobo_highlights;
pub use kobo_highlights::{
    HighlightLocation, KoboHighlight, KoboSpanPoint, kobo_highlight_locations, kobo_locations_match,
};

/// Characters of text compared to find a place. Long enough to be unique in a
/// chapter, short enough to survive small differences in markup.
const MATCH_CHARS: usize = 48;
/// The shortest text worth matching on.
const MIN_MATCH_CHARS: usize = 12;

/// The chapter path and span fragment of a Kobo place, `None` for anything else
/// (an Adobe position in a plain EPUB, or no fragment). Accepts both firmware
/// 4.x (`chapter#kobo.3.1`) and 6.x (`chapter#kobo.3.1:204`).
pub fn split_kobo_place(chapter: &str) -> Option<(&str, &str)> {
    let (path, span) = chapter.split_once('#')?;
    split_kobo_span(span)?;
    (!path.is_empty()).then_some((path, span))
}

/// Splits a Kobo span fragment into its element id and optional UTF-16 offset
/// (written by Kobo firmware 6.x as `kobo.N.M:offset`).
fn split_kobo_span(fragment: &str) -> Option<(&str, usize)> {
    let (span, offset) = match fragment.split_once(':') {
        Some((span, offset)) => (span, offset.parse::<usize>().ok()?),
        None => (fragment, 0),
    };
    span.starts_with("kobo.").then_some((span, offset))
}

/// The desktop reader anchor for a Kobo bookmark.
pub struct ReaderAnchor {
    pub href: String,
    pub cfi: String,
    pub quote: Option<String>,
}

/// Maps a bookmark from the actual device copy to the desktop EPUB.
/// Span locations are matched by quote. For plain EPUB Adobe points, the
/// library and device chapters must have the same XHTML before using the
/// point's DOM path and byte offset.
pub fn reader_anchor_for_kobo_bookmark(
    device_book: &Path,
    library_epub: &Path,
    bookmark: &str,
) -> Result<Option<ReaderAnchor>> {
    if let Some((href, span)) = split_kobo_place(bookmark) {
        let Some(quote) = kobo_span_text(device_book, href, span)? else {
            return Ok(None);
        };
        return Ok(
            cfi_and_href_for_quote(library_epub, href, &quote)?.map(|(href, cfi)| ReaderAnchor {
                href,
                cfi,
                quote: Some(quote),
            }),
        );
    }
    let (href, fragment) = bookmark.split_once('#').unwrap_or((bookmark, ""));
    if href.is_empty() || (!fragment.is_empty() && !fragment.starts_with("point(")) {
        return Ok(None);
    }

    let Some(device_xhtml) = read_chapter(device_book, href)? else {
        return Ok(None);
    };
    let mut zip = open_zip(library_epub)?;
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container)?;
    let package = read_entry(&mut zip, &opf_path)?;
    let Some((spine, href)) = spine_step(&parse(&package)?, &opf_path, href) else {
        return Ok(None);
    };
    let xhtml = read_entry(&mut zip, &href)?;
    let doc = parse(&xhtml)?;
    let Some(body) = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("body"))
    else {
        return Ok(None);
    };
    let (steps, quote) = if fragment.is_empty() {
        // A bare path can be a KEPUB chapter with no spans. Its markup can
        // differ, so compare the visible chapter text before using the start.
        let text = Text::of(&doc).plain;
        if text != Text::of(&parse(&device_xhtml)?).plain {
            return Ok(None);
        }
        (
            element_steps(body),
            text.chars().take(MATCH_CHARS * 2).collect(),
        )
    } else {
        if device_xhtml != xhtml {
            return Ok(None);
        }
        let Some(anchor) = adobe_anchor(&doc, body, fragment) else {
            return Ok(None);
        };
        anchor
    };
    Ok(Some(ReaderAnchor {
        href,
        cfi: format!("epubcfi({spine}!{steps})"),
        quote: (!quote.is_empty()).then_some(quote),
    }))
}

/// NickelInkSync's scope notes document the Kobo Adobe point format: a
/// one-based path from HTML over elements and text (comments are skipped),
/// with a UTF-8 byte offset into the final text. Foliate CFIs use UTF-16.
/// <https://github.com/dkuester/NickelInkSync/blob/main/SCOPE.md>
fn adobe_anchor(doc: &Document, body: Node, fragment: &str) -> Option<(String, String)> {
    let (path, offset) = fragment
        .strip_prefix("point(/1/")?
        .strip_suffix(')')?
        .rsplit_once(':')?;
    let mut node = doc.root_element();
    for step in path.split('/') {
        let index = step.parse::<usize>().ok()?.checked_sub(1)?;
        let mut previous_was_text = false;
        node = node
            .children()
            .filter(|child| child.is_element() || child.is_text())
            .filter(|child| {
                let adjacent_text = child.is_text() && previous_was_text;
                previous_was_text = child.is_text();
                !adjacent_text
            })
            .nth(index)?;
    }
    if !node.is_text() || !node.ancestors().any(|ancestor| ancestor == body) {
        return None;
    }
    if node
        .ancestors()
        .any(|ancestor| ancestor.has_tag_name("script") || ancestor.has_tag_name("style"))
        || doc.descendants().any(|candidate| {
            candidate.attribute("cfi-skip").is_some() || candidate.attribute("cfi-inert").is_some()
        })
    {
        return None;
    }

    let parent = node.parent_element()?;
    let preceding_elements = node
        .prev_siblings()
        .skip(1)
        .filter(Node::is_element)
        .count();
    let step = preceding_elements * 2 + 1;
    let mut offset = offset.parse::<usize>().ok()?;
    let mut units = 0;
    // Nickel joins text around comments, as CFI does. Find the concrete
    // text node at the byte offset and count UTF-16 units from the start.
    let (node, suffix) = node
        .next_siblings()
        .take_while(|sibling| !sibling.is_element())
        .filter(Node::is_text)
        .find_map(|sibling| {
            let text = sibling.text()?;
            if offset <= text.len() {
                return Some((sibling, text));
            }
            offset -= text.len();
            units += text.encode_utf16().count();
            None
        })?;
    let prefix = suffix.get(..offset)?;
    units += prefix.encode_utf16().count();
    let steps = format!("{}/{step}:{units}", element_steps(parent));
    let visible = Text::of(doc);
    let next_text = visible
        .runs
        .iter()
        .skip_while(|run| run.node != node)
        .skip(1)
        .filter_map(|run| run.node.text())
        .flat_map(str::chars);
    let quote = suffix[offset..]
        .chars()
        .chain(next_text)
        .take(MATCH_CHARS * 4)
        .collect::<String>();
    let quote: String = quote
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MATCH_CHARS * 2)
        .collect();
    Some((steps, quote))
}

/// The text from a span (with optional `:offset` UTF-16 code-unit offset from
/// Kobo firmware 6.x) onwards in a KEPUB chapter, whitespace collapsed.
pub fn kobo_span_text(kepub: &Path, chapter: &str, span: &str) -> Result<Option<String>> {
    let Some(xhtml) = read_chapter(kepub, chapter)? else {
        return Ok(None);
    };
    let doc = parse(&xhtml)?;
    Ok(kobo_span_text_in_doc(&doc, span))
}

fn kobo_span_text_in_doc(doc: &Document, span: &str) -> Option<String> {
    let (span_id, utf16_offset) = split_kobo_span(span)?;
    let start = doc
        .descendants()
        .find(|n| n.is_element() && n.attribute("id") == Some(span_id))?;
    let text = Text::of(doc);
    if utf16_offset > 0
        && let Some(quote) = quote_from_span_offset(&text, start, utf16_offset)
    {
        return Some(quote);
    }
    // The first text inside or after the span.
    let at = text
        .runs
        .iter()
        .find(|run| {
            run.node.ancestors().any(|a| a == start)
                || run.node.range().start >= start.range().start
        })
        .map(|run| run.start)?;
    Some(text.plain.chars().skip(at).take(MATCH_CHARS * 2).collect())
}

fn quote_from_span_offset(text: &Text, start: Node, mut utf16_offset: usize) -> Option<String> {
    for (run_index, run) in text.runs.iter().enumerate() {
        if !run.node.ancestors().any(|a| a == start) {
            continue;
        }
        let s = run.node.text()?;
        for (byte_index, ch) in s.char_indices() {
            if utf16_offset == 0 {
                let next_text = text.runs[run_index + 1..]
                    .iter()
                    .filter_map(|next| next.node.text())
                    .flat_map(str::chars);
                let quote: String = s[byte_index..]
                    .chars()
                    .chain(next_text)
                    .take(MATCH_CHARS * 4)
                    .collect();
                let collapsed: String = quote
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(MATCH_CHARS * 2)
                    .collect();
                return (!collapsed.is_empty()).then_some(collapsed);
            }
            let len = ch.len_utf16();
            if utf16_offset < len {
                return None;
            }
            utf16_offset -= len;
        }
    }
    None
}

/// A CFI for the place in the EPUB's `href` chapter whose text starts with
/// `quote`, or failing that the chapter's start. `None` when the chapter
/// isn't in the book's spine.
pub fn cfi_for_quote(epub: &Path, href: &str, quote: &str) -> Result<Option<String>> {
    Ok(cfi_and_href_for_quote(epub, href, quote)?.map(|(_, cfi)| cfi))
}

fn cfi_and_href_for_quote(
    epub: &Path,
    href: &str,
    quote: &str,
) -> Result<Option<(String, String)>> {
    let mut zip = open_zip(epub)?;
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container)?;
    let package = read_entry(&mut zip, &opf_path)?;
    let package = parse(&package)?;
    let Some((base, path)) = spine_step(&package, &opf_path, href) else {
        return Ok(None);
    };
    let Ok(xhtml) = read_entry(&mut zip, &path) else {
        return Ok(None);
    };
    let doc = parse(&xhtml)?;
    let target =
        find(&Text::of(&doc), quote).or_else(|| doc.descendants().find(|n| n.has_tag_name("body")));
    let cfi = match target {
        Some(node) => format!("epubcfi({base}!{})", element_steps(node)),
        None => format!("epubcfi({base}!/4)"),
    };
    Ok(Some((path, cfi)))
}

/// The Kobo place (`chapter#kobo.x.y`) in a KEPUB chapter whose text starts
/// with `quote`: the span holding the start of the match.
pub fn kobo_place_for_quote(kepub: &Path, chapter: &str, quote: &str) -> Result<Option<String>> {
    let Some(path) = chapter_path(kepub, chapter)? else {
        return Ok(None);
    };
    let Some(xhtml) = read_chapter(kepub, &path)? else {
        return Ok(None);
    };
    let doc = parse(&xhtml)?;
    let span = find(&Text::of(&doc), quote).and_then(|node| {
        node.ancestors()
            .find(|a| a.is_element() && a.attribute("id").is_some_and(|id| id.starts_with("kobo.")))
    });
    Ok(span
        .and_then(|s| s.attribute("id"))
        .map(|id| format!("{path}#{id}")))
}

/// A chapter's path as stored in the KEPUB: `href` itself, or the entry
/// with the same name when the two were written with different folders.
fn chapter_path(book: &Path, href: &str) -> Result<Option<String>> {
    let zip = open_zip(book)?;
    if zip.index_for_name(href).is_some() {
        return Ok(Some(href.to_owned()));
    }
    let name = href.rsplit('/').next().unwrap_or(href);
    let matches: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.name_for_index(i)?.ok().map(|n| n.to_string()))
        .filter(|n| n.rsplit('/').next() == Some(name))
        .collect();
    Ok((matches.len() == 1).then(|| matches[0].clone()))
}

fn read_chapter(book: &Path, chapter: &str) -> Result<Option<String>> {
    let mut zip = open_zip(book)?;
    Ok(read_entry(&mut zip, chapter).ok())
}

fn parse(text: &str) -> Result<Document<'_>> {
    crate::xml::parse_with_dtd(text).map_err(Error::Invalid)
}

/// The CFI step to `href`'s spine item, as foliate builds it from the
/// package document, and the chapter's path in the zip.
fn spine_step(package: &Document, opf_path: &str, href: &str) -> Option<(String, String)> {
    let root = package.root_element();
    let mut items = HashMap::new();
    for item in root.descendants().filter(|n| n.has_tag_name("item")) {
        if let Some(id) = item.attribute("id") {
            items.entry(id).or_insert(item);
        }
    }
    let spine = root.children().find(|n| n.has_tag_name("spine"))?;
    let wanted = href.rsplit('/').next().unwrap_or(href);
    let mut by_name = None;
    let mut ambiguous = false;
    let mut found = None;
    for itemref in spine.children().filter(Node::is_element) {
        let idref = itemref.attribute("idref")?;
        let Some(path) = items
            .get(idref)
            .and_then(|i| i.attribute("href"))
            .map(|h| resolve_href(opf_path, h))
        else {
            continue;
        };
        if path == href {
            found = Some((itemref, path));
            break;
        }
        if path.rsplit('/').next() == Some(wanted) {
            ambiguous |= by_name.replace((itemref, path)).is_some();
        }
    }
    // Finding a step counts the siblings before it, so only the one that
    // matched is worked out: a spine can be very long.
    let (itemref, path) = found.or_else(|| by_name.filter(|_| !ambiguous))?;
    let step = format!("{}{}", element_step(spine), element_step_with_id(itemref));
    Some((step, path))
}

/// Steps from `<html>` down to `node`: `/4/2/6`.
fn element_steps(node: Node) -> String {
    let mut steps: Vec<String> = node
        .ancestors()
        .filter(Node::is_element)
        .take_while(|n| n.parent().is_some_and(|p| p.is_element()))
        .map(element_step)
        .collect();
    steps.reverse();
    steps.concat()
}

/// `/n` for an element: its place among its parent's element children,
/// doubled, counting from 2.
fn element_step(node: Node) -> String {
    let k = node
        .prev_siblings()
        .skip(1)
        .filter(|n| n.is_element() && n.attribute("cfi-inert").is_none())
        .count();
    format!("/{}", 2 * (k + 1))
}

fn element_step_with_id(node: Node) -> String {
    match node.attribute("id") {
        Some(id) if !id.is_empty() => format!("{}[{}]", element_step(node), escape(id)),
        _ => element_step(node),
    }
}

fn escape(id: &str) -> String {
    id.chars()
        .flat_map(|c| {
            let special = "^[](),;=".contains(c);
            special.then_some('^').into_iter().chain([c])
        })
        .collect()
}

/// A chapter's text, whitespace collapsed, and where each text node starts.
struct Text<'a, 'input> {
    plain: String,
    runs: Vec<Run<'a, 'input>>,
}

struct Run<'a, 'input> {
    /// Character offset in `plain`.
    start: usize,
    node: Node<'a, 'input>,
}

impl<'a, 'input> Text<'a, 'input> {
    fn of(doc: &'a Document<'input>) -> Self {
        let mut plain = String::new();
        let mut count = 0;
        let mut runs = Vec::new();
        let mut space = true;
        let body = doc
            .descendants()
            .find(|n| n.has_tag_name("body"))
            .unwrap_or_else(|| doc.root_element());
        for node in body.descendants().filter(Node::is_text) {
            if node
                .ancestors()
                .any(|a| a.has_tag_name("script") || a.has_tag_name("style"))
            {
                continue;
            }
            runs.push(Run { start: count, node });
            for c in node.text().unwrap_or_default().chars() {
                if c.is_whitespace() {
                    if !space {
                        plain.push(' ');
                        count += 1;
                        space = true;
                    }
                } else {
                    plain.push(c);
                    count += 1;
                    space = false;
                }
            }
        }
        Self { plain, runs }
    }
}

/// The element holding the start of `quote`'s first words in `text`.
fn find<'a, 'input>(text: &Text<'a, 'input>, quote: &str) -> Option<Node<'a, 'input>> {
    let quote: String = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = quote.chars().collect();
    let mut len = chars.len().min(MATCH_CHARS);
    while len >= MIN_MATCH_CHARS {
        let needle: String = chars[..len].iter().collect();
        if let Some(byte) = text.plain.find(&needle) {
            let at = text.plain[..byte].chars().count();
            let run = text.runs.iter().rev().find(|r| r.start <= at)?;
            return run.node.parent_element();
        }
        len /= 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kobo_places_are_split() {
        assert_eq!(
            split_kobo_place("OEBPS/ch2.xhtml#kobo.3.1"),
            Some(("OEBPS/ch2.xhtml", "kobo.3.1"))
        );
        assert_eq!(
            split_kobo_place("OEBPS/ch2.xhtml#kobo.17.1:204"),
            Some(("OEBPS/ch2.xhtml", "kobo.17.1:204"))
        );
        assert_eq!(split_kobo_place("OEBPS/ch2.xhtml#kobo.17.1:bad"), None);
        assert_eq!(split_kobo_place("OEBPS/ch2.xhtml"), None);
        assert_eq!(split_kobo_place("OEBPS/ch2.xhtml#point(/1/4/2:0)"), None);
    }

    #[test]
    fn kobo_span_text_handles_firmware_6_utf16_offsets() {
        let doc = parse(
            "<html><body><p><span id=\"kobo.17.1\">😀 alt See hören und mehr Text.</span></p></body></html>",
        )
        .unwrap();
        assert_eq!(
            kobo_span_text_in_doc(&doc, "kobo.17.1:3").as_deref(),
            Some("alt See hören und mehr Text.")
        );
        // Inside a surrogate pair falls back to the span's start.
        assert_eq!(
            kobo_span_text_in_doc(&doc, "kobo.17.1:1").as_deref(),
            Some("😀 alt See hören und mehr Text.")
        );
    }

    #[test]
    fn adobe_point_converts_byte_offset_to_utf16_and_skips_comments() {
        let doc = parse("<html><head/><body> \n<!-- comment --><p>Aé😀The rest of this paragraph.</p></body></html>").unwrap();
        let body = doc
            .descendants()
            .find(|node| node.has_tag_name("body"))
            .unwrap();
        assert_eq!(
            adobe_anchor(&doc, body, "point(/1/2/2/1:7)"),
            Some((
                "/4/2/1:4".to_owned(),
                "The rest of this paragraph.".to_owned()
            ))
        );
        assert_eq!(adobe_anchor(&doc, body, "point(/1/2/2/1:2)"), None);
        assert_eq!(adobe_anchor(&doc, body, "point(/1/2/2/1:999)"), None);
        assert_eq!(adobe_anchor(&doc, body, "point(/1/2/0/1:0)"), None);
    }

    #[test]
    fn adobe_point_counts_text_on_both_sides_of_a_comment() {
        let doc = parse("<html><body><p>é<!-- comment -->😀The rest</p></body></html>").unwrap();
        let body = doc
            .descendants()
            .find(|node| node.has_tag_name("body"))
            .unwrap();
        assert_eq!(
            adobe_anchor(&doc, body, "point(/1/1/1/1:6)"),
            Some(("/2/2/1:3".to_owned(), "The rest".to_owned()))
        );
        assert_eq!(adobe_anchor(&doc, body, "point(/1/1/1/2:0)"), None);
    }

    #[test]
    fn steps_count_element_children_only() {
        let doc = Document::parse(
            "<html><head/><body>text<p>a</p><!-- c --><div><p>b</p><p id=\"x\">c</p></div></body></html>",
        )
        .unwrap();
        let target = doc
            .descendants()
            .find(|n| n.attribute("id") == Some("x"))
            .unwrap();
        assert_eq!(element_steps(target), "/4/4/4");
        let text = Text::of(&doc);
        assert_eq!(text.plain, "textabc");
        assert_eq!(find(&text, "abc and more").map(|_| ()), None);
        assert_eq!(escape("a[b]"), "a^[b^]");
    }
}
