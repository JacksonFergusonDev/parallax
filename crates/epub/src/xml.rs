//! XML parsing with limits. Books are downloaded files, and every walk over a
//! parsed document here assumes it isn't absurdly large or deep.

use roxmltree::{Document, ParsingOptions};

/// Elements and text runs in one document. The largest real chapters have
/// tens of thousands.
const MAX_NODES: u32 = 2_000_000;
/// How deep elements may nest. Browsers stop at 512 too.
const MAX_DEPTH: usize = 512;
/// The longest a declared entity may be.
const MAX_ENTITY: usize = 16;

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
    if !entities_are_small(text) {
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
    for node in doc.descendants() {
        let parent = node.parent().map(|p| p.id());
        while open.last().copied().is_some_and(|id| Some(id) != parent) {
            open.pop();
        }
        open.push(node.id());
        if open.len() > MAX_DEPTH {
            return Err("its elements are nested too deeply".to_owned());
        }
    }
    Ok(doc)
}

/// A few characters referenced many times can expand into gigabytes, so only
/// short declarations are accepted: a character or a symbol, not other
/// entities.
fn entities_are_small(text: &str) -> bool {
    text.split("<!ENTITY").skip(1).all(|declaration| {
        let Some(open) = declaration.find(['"', '\'']) else {
            return true;
        };
        let quote = &declaration[open..=open];
        let value = &declaration[open + 1..];
        let Some(close) = value.find(quote) else {
            return true;
        };
        let value = &value[..close];
        value.len() <= MAX_ENTITY && value.matches('&').count() == value.matches("&#").count()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_ordinary_documents() {
        let text = r#"<!DOCTYPE html [<!ENTITY nbsp "&#160;">]><html>a&nbsp;b</html>"#;
        let doc = parse_with_dtd(text).unwrap();
        assert_eq!(doc.root_element().text(), Some("a\u{a0}b"));
        let nested = format!("{}{}", "<a>".repeat(400), "</a>".repeat(400));
        assert!(parse(&nested).is_ok());
    }

    #[test]
    fn refuses_bombs() {
        let nested = format!("{}{}", "<a>".repeat(600), "</a>".repeat(600));
        assert!(parse(&nested).is_err());
        let text = r#"<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;&a;">]><x>&b;</x>"#;
        assert!(parse_with_dtd(text).is_err());
    }
}
