//! Highlights from devices and from the reader, as one list.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use parallax_epub::positions::HighlightLocation;
use parallax_library::HighlightColor;
use parallax_library::{
    Annotation, Book, BookId, Highlight, HighlightDraft, HighlightFilter, HighlightSort,
    ImportOutcome, Library, Source, select_highlights,
};
use parallax_types::AnnotationKind;
use parallax_types::DeviceKind;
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

fn add(library: &mut Library, dir: &Path, title: &str, author: &str) -> BookId {
    match library.import(&epub(dir, title, author)).unwrap() {
        ImportOutcome::Added { book, .. } => book.id,
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("{other:?}"),
    }
}

fn device(id: &str, serial: &str, text: Option<&str>, note: Option<&str>) -> Annotation {
    Annotation {
        id: id.into(),
        device_serial: serial.into(),
        source: DeviceKind::Kobo,
        kind: if note.is_some() {
            AnnotationKind::Note
        } else {
            AnnotationKind::Highlight
        },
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
        color: HighlightColor::Blue,
    }
}

/// `a` with a verified range in the paragraph the draft highlights.
fn placed(mut a: Annotation, range: &str) -> Annotation {
    a.reader_location = Some(HighlightLocation {
        cfi: format!("epubcfi(/6/4!/4/2,{range})"),
        href: "c1.xhtml".into(),
        fraction: 0.25,
    });
    a
}

struct Fixture {
    library: Library,
    book: BookId,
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
    let mut kobo = placed(
        device("uuid-1", "N1", Some(LONG), Some("Litany")),
        "/1:0,/1:9",
    );
    kobo.on_device = true;
    f.library
        .sync_annotations(f.book, &"N1".into(), &[kobo])
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft(&LONG.replace(". ", ".\n"), None))
        .unwrap();

    let all = f.library.highlights().unwrap();
    assert_eq!(all.len(), 1);
    let h = &all[0];
    assert_eq!(h.sources, [Source::Kobo, Source::Parallax]);
    assert_eq!(h.note.as_deref(), Some("Litany"));
    assert_eq!(h.chapter.as_deref(), Some("Book One"));
    assert_eq!(h.color, Some(HighlightColor::Blue));
    assert_eq!(h.on_device, Some(true));
    assert_eq!(h.created.as_deref(), Some("2026-10-20 20:00:00.000"));
    assert_eq!(h.position, 0);
    assert_eq!(h.place.as_ref().unwrap().href, "c1.xhtml");
}

#[test]
fn keeps_different_notes_apart() {
    let mut f = fixture();
    f.library
        .sync_annotations(
            f.book,
            &"N1".into(),
            &[device("a", "N1", Some(LONG), Some("One"))],
        )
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
            &"N1".into(),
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
    f.library
        .sync_annotations(f.book, &"N1".into(), &[kobo])
        .unwrap();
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
    f.library
        .sync_annotations(f.book, &"N1".into(), &[other])
        .unwrap();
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
            .sync_annotations(
                f.book,
                &serial.into(),
                &[device("a", serial, Some(LONG), None)],
            )
            .unwrap();
    }
    f.library
        .sync_annotations(f.book, &"N1".into(), &[])
        .unwrap();
    let all = f.library.highlights().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].on_device, Some(true));
    f.library
        .sync_annotations(f.book, &"N2".into(), &[])
        .unwrap();
    assert_eq!(f.library.highlights().unwrap()[0].on_device, Some(false));
}

#[test]
fn leaves_out_bookmarks_and_names_kindle_highlights() {
    let mut f = fixture();
    let mut bookmark = device("uuid", "N1", None, None);
    bookmark.kind = AnnotationKind::Bookmark;
    let mut note = device("clip-abc", "G1", None, Some("Only a note"));
    note.chapter = Some("Page 12".into());
    note.source = DeviceKind::Kindle;
    f.library
        .sync_annotations(f.book, &"N1".into(), &[bookmark])
        .unwrap();
    f.library
        .sync_annotations(f.book, &"G1".into(), &[note])
        .unwrap();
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
    f.library
        .sync_annotations(f.book, &"N1".into(), &[early])
        .unwrap();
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
            color: Some(HighlightColor::Blue),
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

#[test]
fn long_passages_at_different_places_stay_apart() {
    let mut f = fixture();
    f.library
        .sync_annotations(
            f.book,
            &"N1".into(),
            &[placed(device("a", "N1", Some(LONG), None), "/1:0,/1:9")],
        )
        .unwrap();
    let mut later = draft(LONG, None);
    later.cfi = "epubcfi(/6/4!/4/200,/1:0,/1:9)".into();
    f.library
        .save_reader_highlight(f.book, None, &later)
        .unwrap();
    assert_eq!(f.library.highlights().unwrap().len(), 2);
}

#[test]
fn ranges_that_overlap_are_the_same_passage() {
    let mut f = fixture();
    // The device's range starts a character later, and names the elements.
    let mut kobo = device("a", "N1", Some(LONG), None);
    kobo.reader_location = Some(HighlightLocation {
        cfi: "epubcfi(/6/4[c1]!/4[body]/2,/1:1,/1:9)".into(),
        href: "c1.xhtml".into(),
        fraction: 0.25,
    });
    f.library
        .sync_annotations(f.book, &"N1".into(), &[kobo])
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft(LONG, None))
        .unwrap();
    assert_eq!(f.library.highlights().unwrap().len(), 1);
}

#[test]
fn a_passage_with_only_one_known_place_stays_apart() {
    let mut f = fixture();
    f.library
        .sync_annotations(f.book, &"N1".into(), &[device("a", "N1", Some(LONG), None)])
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft(LONG, None))
        .unwrap();
    assert_eq!(f.library.highlights().unwrap().len(), 2);
}

/// Which copies ended up together, however the serials sort.
fn grouping(serials: [&str; 3]) -> Vec<(Option<String>, Vec<Source>)> {
    let mut f = fixture();
    for (serial, note) in serials.into_iter().zip([None, Some("x"), Some("y")]) {
        let id = format!("id-{}", note.unwrap_or("none"));
        f.library
            .sync_annotations(
                f.book,
                &serial.into(),
                &[placed(device(&id, serial, Some(LONG), note), "/1:0,/1:9")],
            )
            .unwrap();
    }
    let mut out: Vec<_> = f
        .library
        .highlights()
        .unwrap()
        .into_iter()
        .map(|h| (h.note, h.sources))
        .collect();
    out.sort();
    out
}

#[test]
fn grouping_does_not_depend_on_serial_order() {
    let first = grouping(["N1", "N2", "N3"]);
    for serials in [["N2", "N1", "N3"], ["N3", "N2", "N1"], ["N2", "N3", "N1"]] {
        assert_eq!(grouping(serials), first, "{serials:?}");
    }
    // The copy without a note could go with either note, so with neither.
    assert_eq!(first.len(), 3);
}

#[test]
fn what_is_written_out_has_no_serial_number() {
    let mut f = fixture();
    f.library
        .sync_annotations(
            f.book,
            &"N905SECRET".into(),
            &[device("a", "N905SECRET", Some(LONG), None)],
        )
        .unwrap();
    let all = f.library.highlights().unwrap();
    let json = serde_json::to_string(&all).unwrap();
    assert!(!json.contains("N905SECRET"), "{json}");
}

#[test]
fn counts_match_what_is_listed() {
    let mut f = fixture();
    let other = add(&mut f.library, f.dir.path(), "Emma", "Jane Austen");
    let mut markup = device("m", "N1", Some("Scribbled on."), None);
    markup.kind = AnnotationKind::Markup;
    let mut bare = device("b", "N1", None, None);
    bare.kind = AnnotationKind::Bookmark;
    let blank = device("e", "N1", Some(" \u{a0}\n"), None);
    let mut noted = device("n", "N1", None, Some("Why I marked this"));
    noted.kind = AnnotationKind::Bookmark;
    f.library
        .sync_annotations(f.book, &"N1".into(), &[markup, bare, blank, noted])
        .unwrap();
    let mut page = draft("Page 3", None);
    page.href = "comic-page/2".into();
    page.cfi = "comic-page/2".into();
    f.library
        .save_reader_highlight(f.book, None, &page)
        .unwrap();
    f.library
        .save_reader_highlight(other, None, &draft("Badly done.", None))
        .unwrap();

    let listed = f.library.highlights().unwrap();
    for book in [f.book, other] {
        let shown = listed.iter().filter(|h| h.book_id == book).count();
        assert_eq!(f.library.highlight_count(book).unwrap(), shown);
    }
    let all = f.library.highlight_counts().unwrap();
    assert_eq!((all[&f.book], all[&other], all.len()), (2, 1, 2));
}

#[test]
fn orders_a_book_by_place_when_every_place_is_known() {
    let mut f = fixture();
    let mut second = placed(device("a", "N1", Some("Second."), None), "/3:0,/3:5");
    second.position = 0.1;
    f.library
        .sync_annotations(f.book, &"N1".into(), &[second])
        .unwrap();
    for (text, cfi) in [("Third.", "/4/6"), ("First.", "/2/2")] {
        let mut made = draft(text, None);
        made.cfi = format!("epubcfi(/6/4!{cfi},/1:0,/1:5)");
        f.library
            .save_reader_highlight(f.book, None, &made)
            .unwrap();
    }
    assert_eq!(in_book_order(&f), ["First.", "Second.", "Third."]);
}

#[test]
fn otherwise_orders_a_book_by_where_it_was_made() {
    let mut f = fixture();
    // Kobo and Kindle positions are on unrelated scales.
    let mut kindle = device("clip-1", "G1", Some("Kindle."), None);
    kindle.position = 1.0;
    kindle.source = DeviceKind::Kindle;
    let mut kobo = device("k", "N1", Some("Kobo."), None);
    kobo.position = 7.0;
    f.library
        .sync_annotations(f.book, &"G1".into(), &[kindle])
        .unwrap();
    f.library
        .sync_annotations(f.book, &"N1".into(), &[kobo])
        .unwrap();
    f.library
        .save_reader_highlight(f.book, None, &draft("Parallax.", None))
        .unwrap();
    assert_eq!(in_book_order(&f), ["Kobo.", "Kindle.", "Parallax."]);
}

fn in_book_order(f: &Fixture) -> Vec<String> {
    select_highlights(
        &f.library.books().unwrap(),
        f.library.highlights().unwrap(),
        &HighlightFilter::default(),
        HighlightSort::Book,
    )
    .into_iter()
    .filter_map(|h| h.text)
    .collect()
}
