//! OPF package document handling.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use parallax_types::{MarcRole, Recorded};
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};

use crate::{Error, Metadata, MetadataEdit, Result};

const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const OPF_NS: &str = "http://www.idpf.org/2007/opf";
const CONTAINER_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:container";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Identifier {
    /// e.g. "isbn", "uuid", "calibre"; lowercased.
    pub scheme: Option<String>,
    pub value: String,
}

/// Someone other than an author, with their MARC relator role ("trl"
/// translator, "ill" illustrator, "edt" editor, "nrt" narrator…), as the ePub
/// Extended Metadata calibre plugin (un-pogaz) reads and writes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Contributor {
    pub name: String,
    pub role: Recorded<MarcRole>,
}

/// calibre records itself as the "book producer"; that's left alone.
const PRODUCER_ROLE: &str = "bkp";

/// A creator or contributor's role, lowercased, from EPUB2 `opf:role` or an
/// EPUB3 `refines` meta.
fn role_of(refinements: &Refinements, n: &Node) -> Option<String> {
    n.attribute((OPF_NS, "role"))
        .map(str::to_owned)
        .or_else(|| refinements.get(n.attribute("id"), "role"))
        .map(|r| r.trim().to_lowercase())
}

/// Contributors this crate manages: `dc:contributor`s and non-author
/// `dc:creator`s, except the book producer.
fn is_contributor(refinements: &Refinements, n: &Node) -> bool {
    let role = role_of(refinements, n);
    (is_dc(n, "contributor") || is_dc(n, "creator") && role.as_deref().is_some_and(|r| r != "aut"))
        && role.as_deref() != Some(PRODUCER_ROLE)
}

pub fn rootfile_path(container_xml: &str) -> Result<String> {
    let doc = crate::xml::parse(container_xml)
        .map_err(|e| Error::Invalid(format!("container.xml: {e}")))?;
    doc.descendants()
        .find(|n| n.has_tag_name((CONTAINER_NS, "rootfile")) || n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .map(str::to_owned)
        .ok_or_else(|| Error::Invalid("container.xml has no rootfile".into()))
}

fn metadata_node<'a>(doc: &'a Document) -> Option<Node<'a, 'a>> {
    doc.root_element()
        .children()
        .find(|n| n.has_tag_name((OPF_NS, "metadata")) || n.tag_name().name() == "metadata")
}

fn is_dc(n: &Node, name: &str) -> bool {
    n.has_tag_name((DC_NS, name))
}

fn is_meta(n: &Node) -> bool {
    n.is_element() && n.tag_name().name() == "meta"
}

fn text(n: &Node) -> Option<String> {
    let t: String = n
        .descendants()
        .filter(roxmltree::Node::is_text)
        .filter_map(|d| d.text())
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

/// The EPUB3 `<meta refines="#id" property="...">` elements, found once so
/// that looking one up doesn't search all the metadata.
struct Refinements<'a, 'input>(HashMap<(&'a str, &'a str), Node<'a, 'input>>);

impl<'a, 'input> Refinements<'a, 'input> {
    fn of(meta: &Node<'a, 'input>) -> Self {
        let mut found = HashMap::new();
        for m in meta.children().filter(is_meta) {
            if let (Some(refines), Some(property)) =
                (m.attribute("refines"), m.attribute("property"))
                && let Some(id) = refines.strip_prefix('#')
            {
                // The first one counts.
                found.entry((id, property)).or_insert(m);
            }
        }
        Self(found)
    }

    fn get(&self, id: Option<&str>, property: &str) -> Option<String> {
        self.0.get(&(id?, property)).and_then(text)
    }
}

pub fn read_metadata(doc: &Document) -> Metadata {
    let Some(meta) = metadata_node(doc) else {
        return Metadata::default();
    };
    let children: Vec<Node> = meta.children().filter(Node::is_element).collect();
    let refinements = Refinements::of(&meta);
    let named_meta = |name: &str| {
        children
            .iter()
            .find(|n| is_meta(n) && n.attribute("name") == Some(name))
            .and_then(|n| n.attribute("content"))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    };

    let authors = children
        .iter()
        .filter(|n| is_dc(n, "creator"))
        .filter(|n| is_author(&refinements, n))
        .filter_map(text)
        .collect();

    // calibre-style series first; EPUB3 collections as a fallback.
    let (series, series_index) = match named_meta("calibre:series") {
        Some(series) => (Some(series), named_meta("calibre:series_index")),
        None => children
            .iter()
            .find(|n| is_meta(n) && n.attribute("property") == Some("belongs-to-collection"))
            .map_or((None, None), |n| {
                (
                    text(n),
                    refinements.get(n.attribute("id"), "group-position"),
                )
            }),
    };

    let identifiers = children
        .iter()
        .filter(|n| is_dc(n, "identifier"))
        .filter_map(|n| {
            let raw = text(n)?;
            let attr_scheme = n.attribute((OPF_NS, "scheme")).map(str::to_lowercase);
            let (prefix_scheme, value) =
                match raw.strip_prefix("urn:").and_then(|r| r.split_once(':')) {
                    Some((scheme, value)) => (Some(scheme.to_lowercase()), value.to_owned()),
                    None => (None, raw),
                };
            Some(Identifier {
                scheme: attr_scheme.or(prefix_scheme),
                value,
            })
        })
        .collect();

    let contributors = children
        .iter()
        .filter(|n| is_contributor(&refinements, n))
        .filter_map(|n| {
            Some(Contributor {
                name: text(n)?,
                role: role_of(&refinements, n).map_or(MarcRole::Contributor.into(), Recorded::from),
            })
        })
        .collect();

    let first_dc = |name: &str| children.iter().find(|n| is_dc(n, name)).and_then(text);
    Metadata {
        contributors,
        title: first_dc("title"),
        authors,
        series,
        series_index,
        tags: children
            .iter()
            .filter(|n| is_dc(n, "subject"))
            .filter_map(text)
            .collect(),
        language: first_dc("language"),
        publisher: first_dc("publisher"),
        published: published(&children),
        description: first_dc("description"),
        identifiers,
    }
}

/// The publication date. EPUB2 can label `dc:date`s with an event, as a file
/// can also record when it was created or modified; unlabelled means published.
fn published(children: &[Node]) -> Option<String> {
    let dates = || children.iter().filter(|n| is_dc(n, "date"));
    let event = |n: &&Node, wanted: Option<&str>| {
        n.attribute((OPF_NS, "event"))
            .map(str::to_lowercase)
            .as_deref()
            == wanted
    };
    dates()
        .find(|n| event(n, Some("publication")))
        .or_else(|| dates().find(|n| event(n, None)))
        .and_then(text)
        .filter(|date| is_real_date(date))
}

/// Starts with a year, and not 0101: calibre's "undefined" date.
fn is_real_date(date: &str) -> bool {
    date.get(..4)
        .is_some_and(|y| y.bytes().all(|b| b.is_ascii_digit()) && y != "0101")
}

/// `(href, media-type)` of the cover image: EPUB3 `cover-image` property,
/// then the EPUB2 `<meta name="cover">` pointer, then an image item whose id or
/// href mentions "cover".
pub fn cover_item(doc: &Document) -> Option<(String, String)> {
    let manifest = doc
        .root_element()
        .children()
        .find(|n| n.tag_name().name() == "manifest")?;
    let items: Vec<Node> = manifest
        .children()
        .filter(|n| n.tag_name().name() == "item")
        .collect();
    let is_image = |n: &&Node| {
        n.attribute("media-type")
            .is_some_and(|m| m.starts_with("image/"))
    };
    let pick = |n: &Node| {
        Some((
            n.attribute("href")?.to_owned(),
            n.attribute("media-type")?.to_owned(),
        ))
    };

    if let Some(item) = items.iter().find(|n| {
        n.attribute("properties")
            .is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image"))
    }) {
        return pick(item);
    }
    let cover_id = metadata_node(doc).and_then(|m| {
        m.children()
            .filter(is_meta)
            .find(|n| n.attribute("name") == Some("cover"))
            .and_then(|n| n.attribute("content"))
    });
    if let Some(item) = cover_id.and_then(|id| {
        items
            .iter()
            .filter(is_image)
            .find(|n| n.attribute("id") == Some(id))
    }) {
        return pick(item);
    }
    items
        .iter()
        .filter(is_image)
        .find(|n| {
            let id = n.attribute("id").unwrap_or_default().to_lowercase();
            let href = n.attribute("href").unwrap_or_default().to_lowercase();
            id.contains("cover") || href.contains("cover")
        })
        .and_then(pick)
}

/// Adds a manifest item for a new cover image at `href` and makes it the
/// cover: removes other `<meta name="cover">` pointers and other items'
/// `cover-image` property, then declares it both ways.
pub fn add_cover_item(opf: &str, href: &str, media_type: &str) -> Result<String> {
    const ID: &str = "parallax-cover";
    let doc = crate::xml::parse_package(opf).map_err(|e| Error::Invalid(format!("OPF: {e}")))?;
    let meta = metadata_node(&doc).ok_or_else(|| Error::Invalid("OPF has no <metadata>".into()))?;
    let manifest = doc
        .root_element()
        .children()
        .find(|n| n.tag_name().name() == "manifest")
        .ok_or_else(|| Error::Invalid("OPF has no <manifest>".into()))?;
    let epub3 = doc
        .root_element()
        .attribute("version")
        .is_some_and(|v| v.starts_with('3'));

    // (range, replacement) splices, applied back to front.
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for old in meta
        .children()
        .filter(|n| is_meta(n) && n.attribute("name") == Some("cover"))
    {
        edits.push((with_leading_whitespace(opf, old.range()), String::new()));
    }
    for item in manifest
        .children()
        .filter(|n| n.tag_name().name() == "item")
    {
        if let Some(attr) = item.attributes().find(|a| a.name() == "properties")
            && attr.value().split_whitespace().any(|p| p == "cover-image")
        {
            let rest: Vec<&str> = attr
                .value()
                .split_whitespace()
                .filter(|p| *p != "cover-image")
                .collect();
            if rest.is_empty() {
                // Drop the whole attribute, including the space before it.
                let range = attr.range();
                let start = opf[..range.start].trim_end().len();
                edits.push((start..range.end, String::new()));
            } else {
                edits.push((attr.range_value(), esc(&rest.join(" "))));
            }
        }
    }
    let properties = if epub3 {
        r#" properties="cover-image""#
    } else {
        ""
    };
    let item = format!(
        r#"<item id="{ID}" href="{}" media-type="{}"{properties}/>"#,
        esc(href),
        esc(media_type)
    );
    edits.push((
        closing_insert_point(opf, &manifest)?,
        format!("\n{}{item}", child_indent(opf, &manifest)),
    ));
    let pointer = format!(r#"<meta name="cover" content="{ID}"/>"#);
    edits.push((
        closing_insert_point(opf, &meta)?,
        format!("\n{}{pointer}", child_indent(opf, &meta)),
    ));

    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = opf.to_owned();
    for (range, text) in edits {
        out.replace_range(range, &text);
    }
    Ok(out)
}

/// Empty range just after the last child of `node`, before its closing tag.
fn closing_insert_point(src: &str, node: &Node) -> Result<Range<usize>> {
    let close = src[..node.range().end]
        .rfind("</")
        // A self-closing element has no closing tag of its own.
        .filter(|&at| at >= node.range().start)
        .ok_or_else(|| Error::Invalid(format!("unterminated <{}>", node.tag_name().name())))?;
    let at = src[..close].trim_end().len();
    Ok(at..at)
}

/// Returns `opf` with the managed metadata elements replaced by `edit`.
pub fn apply_edit(opf: &str, edit: &MetadataEdit) -> Result<String> {
    let doc = crate::xml::parse_package(opf).map_err(|e| Error::Invalid(format!("OPF: {e}")))?;
    let meta = metadata_node(&doc).ok_or_else(|| Error::Invalid("OPF has no <metadata>".into()))?;
    let epub3 = doc
        .root_element()
        .attribute("version")
        .is_some_and(|v| v.starts_with('3'));

    // Elements to drop: managed ones, plus EPUB3 refinements pointing at them.
    let refinements = Refinements::of(&meta);
    let managed: Vec<Node> = meta
        .children()
        .filter(|n| {
            is_dc(n, "title")
                || is_dc(n, "creator") && is_author(&refinements, n)
                || edit.contributors.is_some() && is_contributor(&refinements, n)
                || is_dc(n, "subject")
                || is_meta(n)
                    && (matches!(
                        n.attribute("name"),
                        Some("calibre:series" | "calibre:series_index")
                    ) || n.attribute("property") == Some("belongs-to-collection"))
        })
        .collect();
    let dropped_ids: HashSet<String> = managed
        .iter()
        .filter_map(|n| n.attribute("id"))
        .map(|id| format!("#{id}"))
        .collect();
    let managed_ids: HashSet<_> = managed.iter().map(Node::id).collect();
    let mut remove: Vec<Range<usize>> = meta
        .children()
        .filter(|n| {
            managed_ids.contains(&n.id())
                || is_meta(n)
                    && n.attribute("refines")
                        .is_some_and(|r| dropped_ids.contains(r))
        })
        .map(|n| with_leading_whitespace(opf, n.range()))
        .collect();
    remove.sort_by_key(|r| r.start);

    let dc = prefix_for(&meta, DC_NS, "dc");
    let opf_attr = prefix_for(&meta, OPF_NS, "opf");
    let indent = child_indent(opf, &meta);
    let block = render_managed(edit, epub3, &dc, &opf_attr, &indent);

    // Insert just before the closing </metadata> tag.
    let meta_range = meta.range();
    let close = opf[..meta_range.end]
        .rfind("</")
        .filter(|&at| at >= meta_range.start)
        .ok_or_else(|| Error::Invalid("unterminated <metadata>".into()))?;
    let insert_at = opf[..close].trim_end().len();

    let mut out = String::with_capacity(opf.len() + block.len());
    let mut pos = 0;
    for r in remove.iter().filter(|r| r.start < insert_at) {
        out.push_str(&opf[pos..r.start]);
        pos = r.end.max(pos);
    }
    out.push_str(&opf[pos..insert_at]);
    out.push_str(&block);
    out.push_str(&opf[insert_at..]);
    Ok(out)
}

fn is_author(refinements: &Refinements, creator: &Node) -> bool {
    let role = creator
        .attribute((OPF_NS, "role"))
        .map(str::to_owned)
        .or_else(|| refinements.get(creator.attribute("id"), "role"));
    role.is_none_or(|r| r.eq_ignore_ascii_case("aut"))
}

/// Widens `range` to swallow the indentation/newline before it so removals
/// don't leave blank lines.
fn with_leading_whitespace(src: &str, range: Range<usize>) -> Range<usize> {
    let before = src[..range.start].trim_end_matches([' ', '\t']);
    let start = match before.strip_suffix('\n') {
        Some(rest) => rest.strip_suffix('\r').unwrap_or(rest).len(),
        None => range.start,
    };
    start..range.end
}

/// The prefix bound to `ns` at `node`, or an inline declaration fallback.
struct Prefix {
    name: String,
    declare: Option<String>,
}

fn prefix_for(node: &Node, ns: &str, fallback: &str) -> Prefix {
    match node.lookup_prefix(ns) {
        Some(p) if !p.is_empty() => Prefix {
            name: p.to_owned(),
            declare: None,
        },
        _ => Prefix {
            name: fallback.to_owned(),
            declare: Some(format!(" xmlns:{fallback}=\"{ns}\"")),
        },
    }
}

fn child_indent(src: &str, meta: &Node) -> String {
    meta.children().find(Node::is_element).map_or_else(
        || "    ".to_owned(),
        |first| {
            let before = &src[..first.range().start];
            let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
            if line.trim().is_empty() {
                line.to_owned()
            } else {
                "    ".to_owned()
            }
        },
    )
}

fn render_managed(
    edit: &MetadataEdit,
    epub3: bool,
    dc: &Prefix,
    opf: &Prefix,
    indent: &str,
) -> String {
    let d = &dc.name;
    let dd = dc.declare.as_deref().unwrap_or("");
    let mut lines = vec![format!("<{d}:title{dd}>{}</{d}:title>", esc(&edit.title))];
    for (i, author) in edit.authors.iter().enumerate() {
        if epub3 {
            let id = format!("parallax-creator-{}", i + 1);
            lines.push(format!(
                "<{d}:creator{dd} id=\"{id}\">{}</{d}:creator>",
                esc(author)
            ));
            lines.push(format!(
                r##"<meta refines="#{id}" property="role" scheme="marc:relators">aut</meta>"##
            ));
        } else {
            let o = &opf.name;
            let od = opf.declare.as_deref().unwrap_or("");
            lines.push(format!(
                "<{d}:creator{dd}{od} {o}:role=\"aut\">{}</{d}:creator>",
                esc(author)
            ));
        }
    }
    for (i, c) in edit.contributors.iter().flatten().enumerate() {
        let role = esc(&c.role.as_str().trim().to_lowercase());
        if epub3 {
            let id = format!("parallax-contributor-{}", i + 1);
            lines.push(format!(
                "<{d}:contributor{dd} id=\"{id}\">{}</{d}:contributor>",
                esc(&c.name)
            ));
            lines.push(format!(
                r##"<meta refines="#{id}" property="role" scheme="marc:relators">{role}</meta>"##
            ));
        } else {
            let o = &opf.name;
            let od = opf.declare.as_deref().unwrap_or("");
            lines.push(format!(
                "<{d}:contributor{dd}{od} {o}:role=\"{role}\">{}</{d}:contributor>",
                esc(&c.name)
            ));
        }
    }
    for tag in &edit.tags {
        lines.push(format!("<{d}:subject{dd}>{}</{d}:subject>", esc(tag)));
    }
    if let Some(series) = edit.series.as_deref().filter(|s| !s.trim().is_empty()) {
        // calibre's tags are what Kobo tooling and calibre itself read.
        lines.push(format!(
            r#"<meta name="calibre:series" content="{}"/>"#,
            esc(series)
        ));
        if let Some(index) = &edit.series_index {
            lines.push(format!(
                r#"<meta name="calibre:series_index" content="{}"/>"#,
                esc(index)
            ));
        }
        if epub3 {
            lines.push(format!(
                r#"<meta property="belongs-to-collection" id="parallax-series">{}</meta>"#,
                esc(series)
            ));
            lines.push(
                r##"<meta refines="#parallax-series" property="collection-type">series</meta>"##
                    .to_owned(),
            );
            if let Some(index) = &edit.series_index {
                lines.push(format!(
                    r##"<meta refines="#parallax-series" property="group-position">{}</meta>"##,
                    esc(index)
                ));
            }
        }
    }
    lines.iter().map(|l| format!("\n{indent}{l}")).collect()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
