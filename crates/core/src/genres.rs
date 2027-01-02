//! Standard genre names for the library's tags.
//!
//! Genres are tags whose name is one of `parallax_metadata::genres`' standard
//! names. A tag that is a genre written another way ("sci-fi", "Non-Fiction",
//! "Thrillers") can be renamed to the standard name. Tags that only mention a
//! genre ("Space Opera") are offered too, but not chosen by default.
//! [`kobo::genres`](crate::kobo::genres) does this for the library and a Kobo's
//! collections together.

use std::collections::{BTreeMap, HashMap, HashSet};

use parallax_library::Library;
use parallax_metadata::genres;
use parallax_types::{BookId, DevicePath};
use serde::Serialize;

/// The genre a book's folder names, by its standard name:
/// `KEpub/Sci-Fi/x.kepub.epub` → "Science Fiction". `None` for other
/// folders ("To read", "KEpub").
pub fn folder_genre(path: &DevicePath) -> Option<&'static str> {
    let mut parts: Vec<&str> = path.as_str().split('/').collect();
    parts.pop();
    let folder = *parts.last()?;
    genres::canonical(folder).or_else(|| genres::from_label(folder).map(|g| g.name))
}

/// `tags` with every genre under its standard name, duplicates removed
/// (ignoring case), order kept.
pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|t| genres::canonical(t).map_or_else(|| t.trim().to_owned(), str::to_owned))
        .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase()))
        .collect()
}

/// A tag to rename across the library.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TagChange {
    pub from: String,
    pub to: String,
    pub book_ids: Vec<BookId>,
    /// The tag is this genre written another way. When false it only
    /// mentions it ("Space Opera"), so it isn't chosen by default.
    pub exact: bool,
}

/// The library's tags to rename. Only reads.
pub fn plan_tags(library: &Library) -> parallax_library::Result<Vec<TagChange>> {
    let mut by_tag: BTreeMap<String, Vec<BookId>> = BTreeMap::new();
    for book in library.books()? {
        for tag in &book.tags {
            by_tag.entry(tag.clone()).or_default().push(book.id);
        }
    }
    let mut tags: Vec<TagChange> = by_tag
        .into_iter()
        .filter_map(|(from, book_ids)| {
            let (to, exact) = match genres::canonical(&from) {
                Some(name) => (name, true),
                None => (genres::classify(&from)?.name, false),
            };
            (to != from).then(|| TagChange {
                from,
                to: to.to_owned(),
                book_ids,
                exact,
            })
        })
        .collect();
    tags.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.from.to_lowercase().cmp(&b.from.to_lowercase()))
    });
    Ok(tags)
}

/// Renames tags across the library; returns how many books changed.
pub(crate) fn rename_tags(
    library: &mut Library,
    renames: &HashMap<&str, &str>,
) -> parallax_library::Result<usize> {
    let mut changed = 0;
    for book in library.books()? {
        if !book.tags.iter().any(|t| renames.contains_key(t.as_str())) {
            continue;
        }
        let mut seen = HashSet::new();
        let tags: Vec<String> = book
            .tags
            .iter()
            .map(|t| {
                renames
                    .get(t.as_str())
                    .map_or(t.as_str(), |to| *to)
                    .to_owned()
            })
            .filter(|t| seen.insert(t.to_lowercase()))
            .collect();
        library.retag(book.id, &tags)?;
        changed += 1;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_tags_use_standard_names() {
        assert_eq!(
            folder_genre(&"KEpub/Sci-Fi/a.kepub.epub".into()),
            Some("Science Fiction")
        );
        assert_eq!(
            folder_genre(&"Non-Fiction/a.epub".into()),
            Some("Nonfiction")
        );
        assert_eq!(folder_genre(&"KEpub/a.kepub.epub".into()), None);
        assert_eq!(folder_genre(&"a.epub".into()), None);
        let tags: Vec<String> = [
            "sci-fi",
            "Science Fiction",
            "Space Opera",
            "Non Fiction",
            " ",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            normalize_tags(&tags),
            ["Science Fiction", "Space Opera", "Nonfiction"]
        );
    }
}
