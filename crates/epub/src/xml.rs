//! XML parsing with limits. Books are downloaded files, and the walks over a
//! parsed document here assume it isn't absurdly large.

use std::collections::HashMap;

use roxmltree::{Document, ParsingOptions};

/// Elements and text runs in one document. The largest real chapters have
/// tens of thousands.
const MAX_NODES: u32 = 2_000_000;
/// The depths of all of a document's nodes, added up. Looking through each
/// node's ancestors costs this much: hundreds of levels are fine, as books
/// have them, and hundreds of thousands aren't.
const MAX_TOTAL_DEPTH: u64 = 100_000_000;
/// The most text that a document's references to its own entities may add.
const MAX_EXPANSION: u64 = 32 << 20;

/// A package document: a list of a book's files and facts about it.
const MAX_PACKAGE_NODES: u32 = 500_000;

pub(crate) fn parse(text: &str) -> Result<Document<'_>, String> {
    with(text, false, MAX_NODES)
}

pub(crate) fn parse_package(text: &str) -> Result<Document<'_>, String> {
    with(text, false, MAX_PACKAGE_NODES)
}

/// Like [`parse`], for documents that may start with a doctype.
pub(crate) fn parse_with_dtd(text: &str) -> Result<Document<'_>, String> {
    if expansion(text) > MAX_EXPANSION {
        return Err("it declares entities too large to expand".to_owned());
    }
    with(text, true, MAX_NODES)
}

fn with(text: &str, allow_dtd: bool, nodes_limit: u32) -> Result<Document<'_>, String> {
    let options = ParsingOptions {
        allow_dtd,
        nodes_limit,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(text, options).map_err(|e| e.to_string())?;
    let mut open = Vec::new();
    let mut total_depth = 0;
    for node in doc.descendants() {
        let parent = node.parent().map(|p| p.id());
        while open.last().copied().is_some_and(|id| Some(id) != parent) {
            open.pop();
        }
        open.push(node.id());
        total_depth += open.len() as u64;
        if total_depth > MAX_TOTAL_DEPTH {
            return Err("its elements are nested too deeply".to_owned());
        }
    }
    Ok(doc)
}

/// How many bytes the references to `text`'s own entities would expand to. A
/// few characters referenced many times can make gigabytes.
fn expansion(text: &str) -> u64 {
    let (values, body) = declared_entities(text);
    if values.is_empty() {
        return 0;
    }
    let mut sizes = HashMap::new();
    references(body)
        .map(|name| expanded_size(name, &values, &mut sizes, 0))
        .fold(0, u64::saturating_add)
}

/// The names in `&name;`, leaving out character references.
fn references(text: &str) -> impl Iterator<Item = &str> {
    text.split('&')
        .skip(1)
        .filter_map(|after| after.split_once(';'))
        .map(|(name, _)| name)
        .filter(|name| !name.starts_with('#'))
}

/// The size of the entity `name` once the entities it refers to are expanded.
fn expanded_size<'a>(
    name: &'a str,
    values: &HashMap<&'a str, &'a str>,
    sizes: &mut HashMap<&'a str, u64>,
    depth: u8,
) -> u64 {
    // One that isn't declared here, such as `&amp;`, adds nothing.
    let Some(value) = values.get(name) else {
        return 0;
    };
    if let Some(&size) = sizes.get(name) {
        return size;
    }
    // The parser gives up on loops and on chains this long.
    if depth > 16 {
        return u64::MAX;
    }
    sizes.insert(name, u64::MAX);
    let size = references(value)
        .map(|inner| expanded_size(inner, values, sizes, depth + 1))
        .fold(value.len() as u64, u64::saturating_add);
    sizes.insert(name, size);
    size
}

/// The general entities with a value in `text`'s doctype, and the text after
/// it. A declaration quoted elsewhere, in a comment say, isn't one, and an
/// external one isn't read by the parser.
fn declared_entities(text: &str) -> (HashMap<&str, &str>, &str) {
    let mut values = HashMap::new();
    let mut rest = text.trim_start_matches('\u{feff}');
    // Only an XML declaration, comments and instructions come before it.
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("<?") {
            rest = past(after, "?>");
        } else if let Some(after) = rest.strip_prefix("<!--") {
            rest = past(after, "-->");
        } else {
            break;
        }
    }
    let Some(doctype) = rest.strip_prefix("<!DOCTYPE") else {
        return (values, rest);
    };
    let (end, mut rest) = past_quoted(doctype, &['[', '>']);
    if end != Some('[') {
        return (values, rest);
    }
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = past(after, "-->");
        } else if let Some(after) = rest.strip_prefix("<?") {
            rest = past(after, "?>");
        } else if let Some(declaration) = rest.strip_prefix("<!") {
            if let Some((name, value)) = declaration.strip_prefix("ENTITY").and_then(entity) {
                // Counting the largest covers repeated declarations.
                let known = values.entry(name).or_insert(value);
                if value.len() > known.len() {
                    *known = value;
                }
            }
            rest = past_quoted(declaration, &['>']).1;
        } else if let Some(after) = rest.strip_prefix(']') {
            return (values, past(after, ">"));
        } else {
            let mut chars = rest.chars();
            if chars.next().is_none() {
                return (values, rest);
            }
            rest = chars.as_str();
        }
    }
}

/// The name and value of a general entity, from what follows `<!ENTITY`.
fn entity(declaration: &str) -> Option<(&str, &str)> {
    let declaration = declaration.trim_start();
    let (name, rest) = declaration.split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (value, _) = rest[1..].split_once(quote)?;
    (name != "%").then_some((name, value))
}

/// What follows the next `end`, or nothing.
fn past<'a>(text: &'a str, end: &str) -> &'a str {
    text.split_once(end).map_or("", |(_, after)| after)
}

/// The first of `ends` outside quotes, and what follows it.
fn past_quoted<'a>(text: &'a str, ends: &[char]) -> (Option<char>, &'a str) {
    let mut quote = None;
    for (i, c) in text.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if ends.contains(&c) {
            return (Some(c), &text[i + c.len_utf8()..]);
        }
    }
    (None, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Declarations that real books have, or merely quote: each must read as
    /// it does without any limit.
    #[test]
    fn keeps_ordinary_documents() {
        let publisher = r#"<!ENTITY publisher "Penguin Random House LLC">"#;
        for text in [
            r#"<!DOCTYPE x [<!ENTITY nbsp "&#160;">]><x>a&nbsp;b</x>"#.to_owned(),
            format!("<!DOCTYPE x [{publisher}]><x>&publisher;</x>"),
            r#"<!DOCTYPE x [<!ENTITY logo SYSTEM "images/publisher-logo.svg" NDATA svg>]><x/>"#
                .to_owned(),
            r#"<!DOCTYPE x [<!ENTITY % latin1 PUBLIC "-//W3C//ENTITIES Latin 1 for XHTML//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml-lat1.ent">]><x/>"#
                .to_owned(),
            r#"<!DOCTYPE x [<!ENTITY co "&#169; ACME"><!ENTITY both "&co; and &co;">]><x>&both;</x>"#
                .to_owned(),
            format!("<x><!-- {publisher} --></x>"),
            format!("<x><![CDATA[{publisher}]]></x>"),
            format!("<!-- a > b --><!DOCTYPE x [<!-- ]> {publisher} -->]><x/>"),
        ] {
            let plain = Document::parse_with_options(
                &text,
                ParsingOptions {
                    allow_dtd: true,
                    ..ParsingOptions::default()
                },
            )
            .unwrap();
            let read = parse_with_dtd(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
            let words = |doc: &Document| -> String {
                doc.descendants().filter_map(|n| n.text()).collect()
            };
            assert_eq!(words(&read), words(&plain), "{text}");
        }
    }

    #[test]
    fn counts_what_entities_expand_to() {
        let text = r#"<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><x>&b;&b;&amp;</x>"#;
        // Each `&b;` is its own 6 bytes and two of 4.
        assert_eq!(expansion(text), 28);
    }

    #[test]
    fn refuses_bombs() {
        let long = "a".repeat(100_000);
        let text = format!(
            r#"<!DOCTYPE x [<!ENTITY a "{long}">]><x>{}</x>"#,
            "&a;".repeat(400)
        );
        assert!(parse_with_dtd(&text).is_err());
        let ten = |name: &str| format!("&{name};").repeat(10);
        let text = format!(
            r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "{}"><!ENTITY c "{}"><!ENTITY d "{}">]><x>{}</x>"#,
            ten("a"),
            ten("b"),
            ten("c"),
            "&d;".repeat(4000)
        );
        assert!(parse_with_dtd(&text).is_err());
        let looped = r#"<!DOCTYPE x [<!ENTITY a "&a;">]><x>&a;</x>"#;
        assert!(parse_with_dtd(looped).is_err());
    }

    #[test]
    fn allows_deep_nesting_but_not_absurd_nesting() {
        let nested = |depth| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        assert!(parse(&nested(5000)).is_ok());
        assert!(parse(&nested(20_000)).is_err());
    }
}
