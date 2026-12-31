//! KoboSpan range alignment, following the visible-text approach in Omnibus:
//! https://github.com/omnibus-library/omnibus/tree/main/db/src/kobo_position
//! The exact KEPUB from the device supplies the span ids and UTF-16 offsets.

use std::{collections::HashMap, path::Path};

use roxmltree::{Document, Node};

use super::{element_steps, parse, spine_step, split_kobo_span};
use crate::{Result, open_zip, opf, read_entry};

#[derive(Clone, Copy)]
pub struct KoboSpanPoint<'a> {
    pub span: &'a str,
    pub offset: usize,
}

impl<'a> KoboSpanPoint<'a> {
    /// A bookmark fragment, with an optional UTF-16 offset as used by Nickel.
    pub fn from_fragment(fragment: &'a str) -> Option<Self> {
        let (span, offset) = split_kobo_span(fragment)?;
        Some(Self { span, offset })
    }
}

/// Checks that Nickel's existing addresses still point to the same positions
/// after re-conversion. No span means a bookmark at the start of the chapter.
pub fn kobo_locations_match(
    old: &Path,
    new: &Path,
    locations: &[(&str, Option<KoboSpanPoint<'_>>)],
) -> Result<bool> {
    if locations.is_empty() {
        return Ok(true);
    }
    let mut old = open_zip(old)?;
    let mut new = open_zip(new)?;
    let mut by_chapter: HashMap<_, Vec<_>> = HashMap::new();
    for &(chapter, point) in locations {
        by_chapter.entry(chapter).or_default().extend(point);
    }
    for (chapter, points) in by_chapter {
        let (Ok(before), Ok(after)) =
            (read_entry(&mut old, chapter), read_entry(&mut new, chapter))
        else {
            return Ok(false);
        };
        let (before, after) = (parse(&before)?, parse(&after)?);
        let (Some(before), Some(after)) = (Chapter::new(&before), Chapter::new(&after)) else {
            return Ok(false);
        };
        if before.text != after.text
            || points.iter().any(|&point| {
                before
                    .span_offset(point)
                    .is_none_or(|offset| after.span_offset(point) != Some(offset))
            })
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub struct KoboHighlight<'a> {
    /// The chapter's full path inside the KEPUB.
    pub chapter: &'a str,
    pub start: KoboSpanPoint<'a>,
    pub end: KoboSpanPoint<'a>,
    pub text: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HighlightLocation {
    pub cfi: String,
    pub href: String,
    pub fraction: f64,
}

/// Finds exact ranges in the library EPUB. An unsupported anchor, a changed
/// chapter or conflicting quotation leaves that highlight unplaced.
pub fn kobo_highlight_locations(
    epub: &Path,
    kepub: &Path,
    highlights: &[KoboHighlight<'_>],
) -> Result<Vec<Option<HighlightLocation>>> {
    let mut source = open_zip(epub)?;
    let mut device = open_zip(kepub)?;
    let container = read_entry(&mut source, "META-INF/container.xml")?;
    let opf_path = opf::rootfile_path(&container)?;
    let package_text = read_entry(&mut source, &opf_path)?;
    let package = parse(&package_text)?;
    let Some(spine) = package
        .root_element()
        .children()
        .find(|n| n.has_tag_name("spine"))
    else {
        return Ok((0..highlights.len()).map(|_| None).collect());
    };
    let section_count = spine
        .children()
        .filter(|n| n.has_tag_name("itemref"))
        .count();
    let mut results: Vec<_> = (0..highlights.len()).map(|_| None).collect();
    let mut chapters: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, highlight) in highlights.iter().enumerate() {
        chapters.entry(highlight.chapter).or_default().push(index);
    }
    for (chapter, indices) in chapters {
        let Some((base, href)) = spine_step(&package, &opf_path, chapter) else {
            continue;
        };
        // The reading-place helper also supports a basename fallback. A range
        // requires an exact chapter so a duplicate basename can't misplace it.
        if href != chapter {
            continue;
        }
        let (Ok(original), Ok(converted)) = (
            read_entry(&mut source, &href),
            read_entry(&mut device, chapter),
        ) else {
            continue;
        };
        let (Ok(original), Ok(converted)) = (parse(&original), parse(&converted)) else {
            continue;
        };
        let (Some(original), Some(converted)) = (Chapter::new(&original), Chapter::new(&converted))
        else {
            continue;
        };
        if !original
            .glyphs
            .iter()
            .map(|g| g.character)
            .eq(converted.glyphs.iter().map(|g| g.character))
        {
            continue;
        }
        let Some(section) = section_of(spine, &base) else {
            continue;
        };
        for index in indices {
            let anchor = &highlights[index];
            results[index] = map_highlight(
                &original,
                &converted,
                &base,
                &href,
                section,
                section_count,
                anchor,
            );
        }
    }
    Ok(results)
}

/// Which of the spine's chapters the CFI step `base` points at.
fn section_of(spine: Node, base: &str) -> Option<usize> {
    let spine_step = super::element_step(spine);
    let base = base.strip_prefix(&spine_step)?;
    // Count siblings once, in order, instead of once for each chapter.
    let mut before = 0;
    let mut section = 0;
    for child in spine.children().filter(Node::is_element) {
        if child.has_tag_name("itemref") {
            let step = format!("/{}", 2 * (before + 1));
            let step = match child.attribute("id") {
                Some(id) if !id.is_empty() => format!("{step}[{}]", super::escape(id)),
                _ => step,
            };
            if step == base {
                return Some(section);
            }
            section += 1;
        }
        before += usize::from(child.attribute("cfi-inert").is_none());
    }
    None
}

struct Chapter<'a, 'input> {
    text: String,
    runs: Vec<TextRun<'a, 'input>>,
    glyphs: Vec<Glyph>,
    units: usize,
}

struct TextRun<'a, 'input> {
    node: Node<'a, 'input>,
    start: usize,
}

struct Glyph {
    character: char,
    start: usize,
    end: usize,
    byte: usize,
}

impl<'a, 'input> Chapter<'a, 'input> {
    fn new(doc: &'a Document<'input>) -> Option<Self> {
        let body = doc.descendants().find(|n| n.has_tag_name("body"))?;
        let mut text = String::new();
        let mut runs = Vec::new();
        let mut glyphs = Vec::new();
        let mut units = 0;
        for node in body.descendants().filter(Node::is_text) {
            if node.ancestors().any(|n| {
                n.has_tag_name("script")
                    || n.has_tag_name("style")
                    || n.attribute("cfi-inert").is_some()
                    || n.has_tag_name("noscript")
            }) {
                continue;
            }
            runs.push(TextRun { node, start: units });
            for character in node.text()?.chars() {
                let start = units;
                units += character.len_utf16();
                if !character.is_whitespace() {
                    glyphs.push(Glyph {
                        character,
                        start,
                        end: units,
                        byte: text.len(),
                    });
                }
                text.push(character);
            }
        }
        Some(Self {
            text,
            runs,
            glyphs,
            units,
        })
    }

    fn span_offset(&self, point: KoboSpanPoint<'_>) -> Option<usize> {
        let mut runs = self.runs.iter().filter(|run| {
            run.node
                .parent_element()
                .is_some_and(|n| n.has_tag_name("span") && n.attribute("id") == Some(point.span))
        });
        let run = runs.next()?;
        if runs.next().is_some() {
            return None;
        }
        let text = run.node.text()?;
        let mut boundaries = text.chars().scan(0, |length, c| {
            *length += c.len_utf16();
            Some(*length)
        });
        if point.offset != 0 && !boundaries.any(|offset| offset == point.offset) {
            return None;
        }
        Some(run.start + point.offset)
    }

    fn cfi_point(&self, offset: usize, at_end: bool) -> Option<(String, String)> {
        let next = self
            .runs
            .partition_point(|run| run.start < offset || (!at_end && run.start == offset));
        let run = self.runs.get(next.checked_sub(1)?)?;
        let parent = run.node.parent_element()?;
        let mut preceding_elements = 0;
        let mut preceding_units = 0;
        for sibling in parent.children() {
            if sibling == run.node {
                break;
            }
            if sibling.is_element() && sibling.attribute("cfi-inert").is_none() {
                preceding_elements += 1;
                preceding_units = 0;
            } else if sibling.is_text() {
                preceding_units += sibling.text()?.encode_utf16().count();
            }
        }
        let text_step = 2 * preceding_elements + 1;
        Some((
            element_steps(parent),
            format!("/{text_step}:{}", preceding_units + offset - run.start),
        ))
    }
}

fn map_highlight(
    original: &Chapter<'_, '_>,
    converted: &Chapter<'_, '_>,
    base: &str,
    href: &str,
    section: usize,
    section_count: usize,
    anchor: &KoboHighlight<'_>,
) -> Option<HighlightLocation> {
    let start = converted.span_offset(anchor.start)?;
    let end = converted.span_offset(anchor.end)?;
    let first = converted.glyphs.partition_point(|g| g.end <= start);
    let last = converted
        .glyphs
        .partition_point(|g| g.start < end)
        .checked_sub(1)?;
    if start >= end || first > last {
        return None;
    }
    let start = original.glyphs.get(first)?;
    let end = original.glyphs.get(last)?;
    let excerpt = &original.text[start.byte..end.byte + end.character.len_utf8()];
    if !excerpt
        .split_whitespace()
        .eq(anchor.text.split_whitespace())
    {
        return None;
    }
    let (from, from_offset) = original.cfi_point(start.start, false)?;
    let (to, to_offset) = original.cfi_point(end.end, true)?;
    let mut common = 0;
    for (from_step, to_step) in from.split('/').skip(1).zip(to.split('/').skip(1)) {
        if from_step != to_step {
            break;
        }
        common += 1 + from_step.len();
    }
    let parent = &from[..common];
    let cfi = format!(
        "epubcfi({base}!{parent},{from}{from_offset},{to}{to_offset})",
        from = &from[common..],
        to = &to[common..]
    );
    Some(HighlightLocation {
        cfi,
        href: href.to_owned(),
        fraction: (section as f64 + start.start as f64 / original.units as f64)
            / section_count as f64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_the_second_occurrence_across_text_nodes_using_utf16() {
        let original =
            parse("<html><body><p>same words</p><p>😀 same <em>words</em>.</p></body></html>")
                .unwrap();
        let converted = parse(
            "<html><body><div><p><span id='kobo.1.1'>same words</span></p><p><span id='kobo.2.1'>😀 same </span><em><span id='kobo.2.2'>words</span></em>.</p></div></body></html>",
        ).unwrap();
        let original = Chapter::new(&original).unwrap();
        let converted = Chapter::new(&converted).unwrap();
        let mut range = KoboHighlight {
            chapter: "ch.xhtml",
            start: KoboSpanPoint {
                span: "kobo.2.1",
                offset: 3,
            },
            end: KoboSpanPoint {
                span: "kobo.2.2",
                offset: 5,
            },
            text: "same words",
        };
        let placed =
            map_highlight(&original, &converted, "/6/2", "ch.xhtml", 0, 1, &range).unwrap();
        assert_eq!(placed.cfi, "epubcfi(/6/2!/2/4,/1:3,/2/1:5)");
        // Offset one is inside the emoji's UTF-16 pair.
        range.start.offset = 1;
        assert!(map_highlight(&original, &converted, "/6/2", "ch.xhtml", 0, 1, &range).is_none());
    }
}
