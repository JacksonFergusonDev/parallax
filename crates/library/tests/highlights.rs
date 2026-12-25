//! Highlights from devices and from the reader, as one list.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use parallax_epub::positions::HighlightLocation;
use parallax_library::{
    Annotation, Book, Highlight, HighlightDraft, HighlightFilter, HighlightSort, ImportOutcome,
    Library, Source, select_highlights,
};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const LONG: &str = "I must not fear. Fear is the mind-killer. Fear is the little-death.";

fn epub(dir: &Path, title: &str, author: &str) -> std::path::PathBuf {
    let path = dir.join(format!("{title}.epub"));
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    for (name, body) in [
        ("mimetype", "application/epub+zip".to_owned()),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "content.opf",
            format!(
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf"><dc:title>{title}</dc:title><dc:creator opf:role="aut">{author}</dc:creator><dc:identifier id="u">urn:x:{title}</dc:identifier></metadata><manifest/><spine/></package>"#
            ),
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

fn add(library: &mut Library, dir: &Path, title: &str, author: &str) -> i64 {
    match library.import(&epub(dir, title, author)).unwrap() {
        ImportOutcome::Added { book, .. } => book.id,
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("{other:?}"),
    }
}

fn device(id: &str, serial: &str, text: Option<&str>, note: Option<&str>) -> Annotation {
    Annotation {
        id: id.into(),
        device_serial: serial.into(),
        kind: if note.is_some() { "note" } else { "highlight" }.into(),
        text: text.map(Into::into),
        note: note.map(Into::into),
        chapter: Some("Book One".into()),
        position: 2.5,
        created: Some("2026-10-20 20:00:00.000".into()),
        modified: None,
        on_device: true,
        reader_location: None,
    }
}

fn draft(text: &str, note: Option<&str>) -> HighlightDraft {
    HighlightDraft {
        cfi: "epubcfi(/6/4!/4/2,/1:0,/1:9)".into(),
        href: "c1.xhtml".into(),
        fraction: 0.25,
        text: text.into(),
        note: note.map(Into::into),
        color: "blue".into(),
    }
}

struct Fixture {
    library: Library,
    book: i64,
    dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = add(&mut library, dir.path(), "Dune", "Frank Herbert");
    Fixture { library, book, dir }
}

#[test]
fn merges_copies_of_a_passage_without_losing_anything() {
    let mut f = fixture();
    let mut kobo = device("uuid-1", "N1", Some(LONG), Some("Litany"));
    kobo.on_device = true;
    f.library.sync_annotations(f.book, "N1", &[kobo]).unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft(&LONG.replace(". ", ".\n"), None))
        .unwrap();

    let all = f.library.highlights().unwrap();
    assert_eq!(all.len(), 1);
    let h = &all[0];
    assert_eq!(h.sources, [Source::Kobo, Source::Parallax]);
    assert_eq!(h.note.as_deref(), Some("Litany"));
    assert_eq!(h.chapter.as_deref(), Some("Book One"));
    assert_eq!(h.color.as_deref(), Some("blue"));
    assert_eq!(h.on_device, Some(true));
    assert_eq!(h.created.as_deref(), Some("2026-10-20 20:00:00.000"));
    assert!((h.position - 2.5).abs() < 1e-9, "the device's order");
    assert_eq!(h.place.as_ref().unwrap().href, "c1.xhtml");
}

#[test]
fn keeps_different_notes_apart() {
    let mut f = fixture();
    f.library
        .sync_annotations(f.book, "N1", &[device("a", "N1", Some(LONG), Some("One"))])
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft(LONG, Some("Another")))
        .unwrap();
    let mut notes: Vec<_> = f
        .library
        .highlights()
        .unwrap()
        .into_iter()
        .filter_map(|h| h.note)
        .collect();
    notes.sort();
    assert_eq!(notes, ["Another", "One"]);
}

#[test]
fn does_not_merge_what_might_be_two_places() {
    let mut f = fixture();
    // Twice on one device, and a short phrase that recurs.
    f.library
        .sync_annotations(
            f.book,
            "N1",
            &[
                device("a", "N1", Some(LONG), None),
                device("b", "N1", Some(LONG), None),
                device("c", "N1", Some("So it goes."), None),
            ],
        )
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft("So it goes.", None))
        .unwrap();
    assert_eq!(f.library.highlights().unwrap().len(), 4);
}

#[test]
fn verified_places_decide_whether_copies_match() {
    let mut f = fixture();
    let mut kobo = device("a", "N1", Some("So it goes."), None);
    kobo.reader_location = Some(HighlightLocation {
        cfi: "epubcfi(/6/4!/4/2,/1:0,/1:9)".into(),
        href: "c1.xhtml".into(),
        fraction: 0.2,
    });
    f.library.sync_annotations(f.book, "N1", &[kobo]).unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft("So it goes.", None))
        .unwrap();
    assert_eq!(f.library.highlights().unwrap().len(), 1, "same range");

    let mut elsewhere = draft(LONG, None);
    elsewhere.href = "c9.xhtml".into();
    let mut other = device("b", "N1", Some(LONG), None);
    other.reader_location = Some(HighlightLocation {
        cfi: "epubcfi(/6/2!/4/2,/1:0,/1:9)".into(),
        href: "c2.xhtml".into(),
        fraction: 0.1,
    });
    f.library.sync_annotations(f.book, "N1", &[other]).unwrap();
    f.library
        .save_reader_highlight(f.book, None, &elsewhere)
        .unwrap();
    let long: Vec<_> = f
        .library
        .highlights()
        .unwrap()
        .into_iter()
        .filter(|h| h.text.as_deref() == Some(LONG))
        .collect();
    assert_eq!(long.len(), 2, "other chapters");
}

#[test]
fn a_passage_removed_from_one_device_is_still_on_the_other() {
    let mut f = fixture();
    for serial in ["N1", "N2"] {
        f.library
            .sync_annotations(f.book, serial, &[device("a", serial, Some(LONG), None)])
            .unwrap();
    }
    f.library.sync_annotations(f.book, "N1", &[]).unwrap();
    let all = f.library.highlights().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].on_device, Some(true));
    f.library.sync_annotations(f.book, "N2", &[]).unwrap();
    assert_eq!(f.library.highlights().unwrap()[0].on_device, Some(false));
}

#[test]
fn leaves_out_bookmarks_and_names_kindle_highlights() {
    let mut f = fixture();
    let mut bookmark = device("uuid", "N1", None, None);
    bookmark.kind = "bookmark".into();
    let mut note = device("clip-abc", "G1", None, Some("Only a note"));
    note.chapter = Some("Page 12".into());
    f.library
        .sync_annotations(f.book, "N1", &[bookmark])
        .unwrap();
    f.library.sync_annotations(f.book, "G1", &[note]).unwrap();
    let mut page = draft("Page 3", None);
    page.href = "comic-page/2".into();
    page.cfi = "comic-page/2".into();
    f.library
        .save_reader_highlight(f.book, None, &page)
        .unwrap();

    let all = f.library.highlights().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].sources, [Source::Kindle]);
    assert_eq!(all[0].text, None);
    assert!(all[0].place.is_none());
    assert!(f.library.parallax_highlights(f.book).unwrap().is_empty());
    assert_eq!(f.library.highlight_count(f.book).unwrap(), 1);

    page.note = Some("Great panel".into());
    f.library
        .save_reader_highlight(f.book, None, &page)
        .unwrap();
    let all = f.library.highlights().unwrap();
    let comic = all
        .iter()
        .find(|h| h.note.as_deref() == Some("Great panel"))
        .unwrap();
    let place = comic.place.as_ref().unwrap();
    assert_eq!((place.href.as_str(), &place.cfi), ("comic-page/2", &None));
    assert_eq!(comic.text, None);
    assert_eq!(comic.chapter.as_deref(), Some("Page 3"));
}

#[test]
fn searches_filters_and_sorts() {
    let mut f = fixture();
    let other = add(&mut f.library, f.dir.path(), "Emma", "Jane Austen");
    let mut early = device("a", "N1", Some("The spice must flow."), Some("Compare"));
    early.created = Some("2026-01-01T00:00:00Z".into());
    f.library.sync_annotations(f.book, "N1", &[early]).unwrap();
    f.library
        .save_reader_highlight(other, None, &draft("Badly done, Emma.", None))
        .unwrap();

    let books: Vec<Book> = f.library.books().unwrap();
    let run = |filter: HighlightFilter, sort| -> Vec<Highlight> {
        select_highlights(&books, f.library.highlights().unwrap(), &filter, sort)
    };
    let texts = |items: Vec<Highlight>| -> Vec<String> {
        items.into_iter().filter_map(|h| h.text).collect()
    };
    let search = |s: &str| HighlightFilter {
        search: Some(s.into()),
        ..Default::default()
    };
    assert_eq!(
        texts(run(HighlightFilter::default(), HighlightSort::Newest)),
        ["Badly done, Emma.", "The spice must flow."]
    );
    assert_eq!(
        texts(run(HighlightFilter::default(), HighlightSort::Book)),
        ["The spice must flow.", "Badly done, Emma."]
    );
    assert_eq!(
        texts(run(search("HERBERT spice"), HighlightSort::Book)).len(),
        1
    );
    assert_eq!(texts(run(search("compare"), HighlightSort::Book)).len(), 1);
    assert_eq!(
        texts(run(search("austen"), HighlightSort::Book)),
        ["Badly done, Emma."]
    );
    assert!(run(search("spice austen"), HighlightSort::Book).is_empty());
    for filter in [
        HighlightFilter {
            book_id: Some(other),
            ..Default::default()
        },
        HighlightFilter {
            source: Some(Source::Parallax),
            ..Default::default()
        },
        HighlightFilter {
            color: Some("blue".into()),
            ..Default::default()
        },
    ] {
        assert_eq!(
            texts(run(filter, HighlightSort::Book)),
            ["Badly done, Emma."]
        );
    }
    let noted = HighlightFilter {
        has_note: true,
        ..Default::default()
    };
    assert_eq!(
        texts(run(noted, HighlightSort::Book)),
        ["The spice must flow."]
    );
}

#[test]
fn a_long_passage_is_found_by_how_it_starts() {
    let f = fixture();
    f.library
        .save_reader_highlight(f.book, None, &draft(&"é".repeat(3_000), None))
        .unwrap();
    let all = f.library.highlights().unwrap();
    let quote = all[0].place.as_ref().unwrap().quote.as_ref().unwrap();
    assert_eq!(quote.chars().count(), 1_000);
}
