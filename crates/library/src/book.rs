//! A book's details, and reading them from the database.

use parallax_epub::{Contributor, Identifier, MetadataEdit};
use parallax_types::{BookCode, BookId, Isbn, Timestamp};
use rusqlite::{OptionalExtension, Row};
use serde::Serialize;

use crate::{
    Direction, Error, Format, Kind, Library, MetadataField, MetadataOrigin, MetadataOrigins, Result,
};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Book {
    pub id: BookId,
    pub title: String,
    pub authors: Vec<String>,
    /// `None` when not read from the EPUB yet; exports then leave the EPUB's
    /// contributors as they are.
    pub contributors: Option<Vec<Contributor>>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub tags: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    /// ISO 8601, to whatever precision the EPUB gives.
    pub published: Option<String>,
    pub description: Option<String>,
    pub identifiers: Vec<Identifier>,
    #[serde(skip_serializing_if = "MetadataOrigins::is_empty")]
    pub metadata_origins: MetadataOrigins,
    /// `None` when the EPUB couldn't be measured.
    pub words: Option<u64>,
    pub pages: Option<u64>,
    /// The pages were worked out from the words, not listed by the publisher.
    pub pages_estimated: bool,
    pub original_name: String,
    pub file_size: u64,
    /// The stored file: EPUB, or CBZ for comics.
    pub format: Format,
    pub kind: Kind,
    /// Which way pages turn; books are always left to right.
    pub direction: Direction,
    pub has_cover: bool,
    /// The cover was chosen by the user rather than taken from the EPUB.
    pub custom_cover: bool,
    /// The custom cover came from the upscaler.
    pub cover_upscaled: bool,
    /// Broken links and cover pages are put right in the copies that are read,
    /// sent and exported. The stored original stays as it was.
    pub repaired: bool,
    pub added_at: Timestamp,
    pub modified_at: Timestamp,
}

impl Book {
    pub fn metadata_locked(&self, field: MetadataField) -> bool {
        self.metadata_origins.get(&field) == Some(&MetadataOrigin::Manual)
    }

    pub fn edit(&self) -> MetadataEdit {
        MetadataEdit {
            title: self.title.clone(),
            authors: self.authors.clone(),
            series: self.series.clone(),
            series_index: self.series_index.clone(),
            tags: self.tags.clone(),
            contributors: self.contributors.clone(),
        }
    }

    pub fn isbn(&self) -> Option<Isbn> {
        isbn_in(&self.identifiers)
    }

    /// Its ISBN, or a comic's barcode: two books with the same one are copies.
    pub fn code(&self) -> Option<BookCode> {
        code_in(&self.identifiers)
    }

    /// Amazon's id for the book: calibre stores one read from a Kindle file
    /// as `mobi-asin:` and one found on Amazon as `amazon:`.
    pub fn asin(&self) -> Option<&str> {
        self.identifier(&["mobi-asin", "amazon", "asin"])
    }

    /// The first identifier with one of these schemes, given either as the
    /// scheme or as a `scheme:` prefix on the value (how calibre writes some).
    pub fn identifier(&self, schemes: &[&str]) -> Option<&str> {
        identifier_in(&self.identifiers, schemes)
    }
}

/// The first identifier that's an ISBN.
fn isbn_in(identifiers: &[Identifier]) -> Option<Isbn> {
    identifiers_in(identifiers, &["isbn"]).find_map(Isbn::parse)
}

/// The first identifier that's an ISBN or a comic's barcode, which
/// `ComicInfo.xml` keeps in the same place.
pub(crate) fn code_in(identifiers: &[Identifier]) -> Option<BookCode> {
    identifiers_in(identifiers, &["isbn"]).find_map(BookCode::parse)
}

fn identifier_in<'a>(identifiers: &'a [Identifier], schemes: &[&str]) -> Option<&'a str> {
    identifiers_in(identifiers, schemes).next()
}

fn identifiers_in<'a>(
    identifiers: &'a [Identifier],
    schemes: &[&str],
) -> impl Iterator<Item = &'a str> {
    identifiers.iter().filter_map(|i| {
        let (scheme, value) = match i.scheme.as_deref() {
            Some(scheme) => (scheme, i.value.as_str()),
            None => i
                .value
                .split_once(':')
                .map(|(scheme, value)| (scheme, value.trim()))?,
        };
        schemes
            .iter()
            .any(|wanted| scheme.eq_ignore_ascii_case(wanted))
            .then_some(value)
    })
}

impl Library {
    pub fn books(&self) -> Result<Vec<Book>> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM books ORDER BY title COLLATE NOCASE, id")?;
        let books = stmt
            .query_map([], book_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(books)
    }

    pub fn book(&self, id: BookId) -> Result<Book> {
        self.conn
            .query_row("SELECT * FROM books WHERE id = ?1", [id], book_from_row)
            .optional()?
            .ok_or(Error::NotFound(id))
    }
}

pub(crate) fn book_from_row(row: &Row) -> rusqlite::Result<Book> {
    let list = |col: &str| -> rusqlite::Result<Vec<String>> {
        Ok(serde_json::from_str(&row.get::<_, String>(col)?).unwrap_or_default())
    };
    Ok(Book {
        id: row.get("id")?,
        title: row.get("title")?,
        authors: list("authors")?,
        series: row.get("series")?,
        series_index: row.get("series_index")?,
        tags: list("tags")?,
        contributors: row
            .get::<_, Option<String>>("contributors")?
            .and_then(|s| serde_json::from_str(&s).ok()),
        language: row.get("language")?,
        publisher: row.get("publisher")?,
        published: row.get("published")?,
        description: row.get("description")?,
        metadata_origins: serde_json::from_str(&row.get::<_, String>("metadata_origins")?)
            .unwrap_or_default(),
        identifiers: serde_json::from_str(&row.get::<_, String>("identifiers")?)
            .unwrap_or_default(),
        words: row.get("words")?,
        pages: row.get("pages")?,
        pages_estimated: row.get("pages_estimated")?,
        original_name: row.get("original_name")?,
        file_size: row.get("file_size")?,
        format: row.get("format")?,
        kind: row.get("kind")?,
        direction: row.get("direction")?,
        has_cover: row.get("has_cover")?,
        custom_cover: row.get("custom_cover")?,
        cover_upscaled: row.get("cover_upscaled")?,
        repaired: row.get("repaired")?,
        added_at: row.get("added_at")?,
        modified_at: row.get("modified_at")?,
    })
}

pub(crate) fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("serialising plain data")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_ids(ids: &[(Option<&str>, &str)]) -> Book {
        Book {
            id: BookId::new(1),
            title: "T".into(),
            authors: vec![],
            contributors: None,
            series: None,
            series_index: None,
            tags: vec![],
            language: None,
            publisher: None,
            published: None,
            description: None,
            metadata_origins: MetadataOrigins::new(),
            identifiers: ids
                .iter()
                .map(|(scheme, value)| Identifier {
                    scheme: scheme.map(str::to_owned),
                    value: (*value).to_owned(),
                })
                .collect(),
            words: None,
            pages: None,
            pages_estimated: true,
            original_name: "t.epub".into(),
            file_size: 1,
            format: Format::Epub,
            kind: Kind::Book,
            direction: Direction::Ltr,
            has_cover: false,
            custom_cover: false,
            cover_upscaled: false,
            repaired: false,
            added_at: "".into(),
            modified_at: "".into(),
        }
    }

    #[test]
    fn identifiers_read_from_scheme_or_value_prefix() {
        let calibre = with_ids(&[
            (None, "calibre:106"),
            (None, "mobi-asin:B0736185ZL"),
            (None, "isbn:9780441013593"),
        ]);
        assert_eq!(calibre.asin(), Some("B0736185ZL"));
        assert_eq!(calibre.isbn(), Isbn::parse("9780441013593"));
        let schemed = with_ids(&[(Some("uuid"), "x"), (Some("AMAZON"), "B01MZI77C0")]);
        assert_eq!(schemed.asin(), Some("B01MZI77C0"));
        assert_eq!(schemed.isbn(), None);
        let second = with_ids(&[(Some("isbn"), "unknown"), (Some("ISBN"), "9780441013593")]);
        assert_eq!(second.isbn(), Isbn::parse("9780441013593"));
    }
}
