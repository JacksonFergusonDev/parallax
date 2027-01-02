//! Exporting a book's highlights and notes.

use parallax_library::{Annotation, Book, ReaderHighlight, Source};
use serde::{Deserialize, Serialize};

/// What a book's annotations can be saved as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum AnnotationFormat {
    Markdown,
    Json,
}

impl AnnotationFormat {
    pub fn write(self, book: &Book, items: &[Annotation], own: &[ReaderHighlight]) -> String {
        match self {
            Self::Markdown => markdown(book, items, own),
            Self::Json => json(book, items, own),
        }
    }
}

/// Readable notes: the book, then each chapter's highlights as quotes with
/// their notes. Bookmarks (no text) are left out. `own`, the highlights made
/// in Parallax, follow under their own heading.
fn markdown(book: &Book, items: &[Annotation], own: &[ReaderHighlight]) -> String {
    let mut out = format!("# {}\n", book.title);
    if !book.authors.is_empty() {
        out.push_str(&format!("\n{}\n", book.authors.join(", ")));
    }
    let mut chapter: Option<&str> = None;
    for a in items
        .iter()
        .filter(|a| a.text.is_some() || a.note.is_some())
    {
        let this = a.chapter.as_deref();
        if this != chapter && this.is_some() {
            out.push_str(&format!("\n## {}\n", this.unwrap_or_default()));
        }
        chapter = this;
        out.push('\n');
        if let Some(text) = &a.text {
            for line in text.lines() {
                out.push_str(&format!("> {line}\n"));
            }
        }
        if let Some(note) = &a.note {
            if a.text.is_some() {
                out.push('\n');
            }
            out.push_str(&format!("{note}\n"));
        }
        if !a.on_device {
            out.push_str(&format!(
                "\n*Removed from the {}.*\n",
                Source::from(a.source).label()
            ));
        }
    }
    if !own.is_empty() {
        out.push_str("\n## Highlighted in Parallax\n");
    }
    for h in own {
        out.push('\n');
        for line in h.text.lines() {
            out.push_str(&format!("> {line}\n"));
        }
        if let Some(note) = &h.note {
            out.push_str(&format!("\n{note}\n"));
        }
    }
    out
}

#[derive(Serialize)]
struct Export<'a> {
    title: &'a str,
    authors: &'a [String],
    series: Option<&'a str>,
    annotations: &'a [Annotation],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    parallax_highlights: &'a [ReaderHighlight],
}

/// Everything, for other tools.
fn json(book: &Book, items: &[Annotation], own: &[ReaderHighlight]) -> String {
    serde_json::to_string_pretty(&Export {
        title: &book.title,
        authors: &book.authors,
        series: book.series.as_deref(),
        annotations: items,
        parallax_highlights: own,
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use parallax_library::{BookId, HighlightColor, HighlightId};
    use parallax_types::{AnnotationKind, DeviceKind};

    use super::*;

    fn a(
        chapter: Option<&str>,
        text: Option<&str>,
        note: Option<&str>,
        on_device: bool,
    ) -> Annotation {
        Annotation {
            id: "x".into(),
            device_serial: "N1".into(),
            source: DeviceKind::Kobo,
            kind: if note.is_some() {
                AnnotationKind::Note
            } else {
                AnnotationKind::Highlight
            },
            text: text.map(Into::into),
            note: note.map(Into::into),
            chapter: chapter.map(Into::into),
            position: 0.0,
            created: None,
            modified: None,
            on_device,
            reader_location: None,
        }
    }

    #[test]
    fn markdown_groups_by_chapter() {
        let book = Book {
            id: BookId::new(1),
            title: "Dune".into(),
            authors: vec!["Frank Herbert".into()],
            contributors: None,
            series: None,
            series_index: None,
            tags: vec![],
            language: None,
            publisher: None,
            published: None,
            description: None,
            metadata_origins: parallax_library::MetadataOrigins::new(),
            identifiers: vec![],
            words: None,
            pages: None,
            pages_estimated: true,
            original_name: "d.epub".into(),
            file_size: 1,
            format: parallax_library::Format::Epub,
            kind: parallax_library::Kind::Book,
            direction: parallax_library::Direction::Ltr,
            has_cover: false,
            custom_cover: false,
            cover_upscaled: false,
            repaired: false,
            added_at: String::new(),
            modified_at: String::new(),
        };
        let items = [
            a(None, Some("Front matter."), None, true),
            a(
                Some("Book One"),
                Some("Fear is the mind-killer.\nI will face my fear."),
                Some("Litany"),
                true,
            ),
            a(Some("Book One"), None, None, true),
            a(Some("Book Two"), Some("Old one."), None, false),
        ];
        assert_eq!(
            markdown(&book, &items, &[]),
            "# Dune\n\nFrank Herbert\n\n> Front matter.\n\n## Book One\n\n> Fear is the mind-killer.\n> I will face my fear.\n\nLitany\n\n## Book Two\n\n> Old one.\n\n*Removed from the Kobo.*\n"
        );
        let gone = Annotation {
            source: DeviceKind::Kindle,
            ..a(None, Some("Old one."), None, false)
        };
        assert!(markdown(&book, &[gone], &[]).ends_with("*Removed from the Kindle.*\n"));
        assert!(json(&book, &items, &[]).contains("\"Litany\""));
        assert!(!json(&book, &items, &[]).contains("parallax_highlights"));

        let own = [ReaderHighlight {
            id: HighlightId::new(7),
            cfi: "epubcfi(/6/4)".into(),
            href: "c1.xhtml".into(),
            fraction: 0.5,
            text: "Made here.".into(),
            note: Some("Mine".into()),
            color: HighlightColor::Yellow,
            created_at: String::new(),
            updated_at: String::new(),
        }];
        assert_eq!(
            markdown(&book, &[], &own),
            "# Dune\n\nFrank Herbert\n\n## Highlighted in Parallax\n\n> Made here.\n\nMine\n"
        );
        let value: serde_json::Value = serde_json::from_str(&json(&book, &items, &own)).unwrap();
        assert_eq!(value["annotations"].as_array().unwrap().len(), 4);
        assert_eq!(value["parallax_highlights"][0]["text"], "Made here.");
    }
}
