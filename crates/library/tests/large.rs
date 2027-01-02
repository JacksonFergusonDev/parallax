//! The paths that have to stay quick with many books: listing them with what
//! each shows, and finding one already there.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use parallax_epub::{Metadata, MetadataEdit};
use parallax_library::HighlightColor;
use parallax_library::{
    Annotation, BookId, HighlightDraft, ImportOutcome, Library, Reading, SnapshotOp,
};
use parallax_types::{AnnotationKind, DeviceKind, ReadStatus};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn epub(dir: &Path, title: &str, author: &str, isbn: &str) -> PathBuf {
    let opf = format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf"><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:identifier id="uid">urn:{title}:{isbn}</dc:identifier><dc:identifier opf:scheme="ISBN">{isbn}</dc:identifier></metadata><manifest/><spine/></package>"#
    );
    let path = dir.join(format!("{title}-{isbn}.epub"));
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    let options = SimpleFileOptions::default();
    zip.start_file("META-INF/container.xml", options).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
    zip.start_file("content.opf", options).unwrap();
    zip.write_all(opf.as_bytes()).unwrap();
    zip.finish().unwrap();
    path
}

fn add(lib: &mut Library, dir: &Path, title: &str, isbn: &str) -> (BookId, Option<BookId>) {
    match lib.import(&epub(dir, title, "Ann Author", isbn)).unwrap() {
        ImportOutcome::Added {
            book,
            possible_duplicate_of,
        } => (book.id, possible_duplicate_of),
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("{other:?}"),
    }
}

fn similar(lib: &Library, title: &str, isbn: Option<&str>) -> Option<BookId> {
    let mut meta = Metadata {
        title: Some(title.to_owned()),
        authors: vec!["Ann Author".to_owned()],
        ..Metadata::default()
    };
    if let Some(isbn) = isbn {
        meta.identifiers = vec![parallax_epub::Identifier {
            scheme: Some("isbn".to_owned()),
            value: isbn.to_owned(),
        }];
    }
    lib.find_similar_to(&meta).unwrap()
}

#[test]
fn matching_follows_adds_edits_removals_and_restores() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    assert_eq!(similar(&lib, "Dune", None), None);

    let (dune, _) = add(&mut lib, dir.path(), "Dune", "9780000000001");
    assert_eq!(similar(&lib, "DUNE!", None), Some(dune));
    let (copy, of) = add(&mut lib, dir.path(), "Dune", "9780000000002");
    assert_eq!(of, Some(dune));
    assert_eq!(
        similar(&lib, "Something else", Some("9780000000002")),
        Some(copy)
    );

    let mut edit: MetadataEdit = lib.book(dune).unwrap().edit();
    edit.title = "Emma".to_owned();
    lib.update(dune, &edit).unwrap();
    assert_eq!(similar(&lib, "Emma", None), Some(dune));
    assert_eq!(similar(&lib, "Dune", None), Some(copy));

    let snapshot = lib.snapshot(SnapshotOp::Remove, None).unwrap();
    lib.remove(copy).unwrap();
    assert_eq!(similar(&lib, "Dune", None), None);
    lib.restore_snapshot(snapshot.file_name().unwrap().to_str().unwrap())
        .unwrap();
    assert_eq!(similar(&lib, "Dune", None), Some(copy));
}

#[test]
fn the_first_match_in_the_librarys_order_wins() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let (by_title, _) = add(&mut lib, dir.path(), "beta", "9780000000001");
    let (by_isbn, _) = add(&mut lib, dir.path(), "Alpha", "9780000000002");
    // "Alpha" sorts before "beta", whatever its case.
    assert_eq!(similar(&lib, "Beta", Some("9780000000002")), Some(by_isbn));
    assert_eq!(similar(&lib, "Beta", None), Some(by_title));
}

#[test]
fn an_isbn_matches_however_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let (plain, _) = add(&mut lib, dir.path(), "Dune", "9780441013593");
    for written in [
        "978-0-441-01359-3",
        "978 0 441 01359 3",
        "urn:isbn:9780441013593",
        "9780441013593 (pbk)",
    ] {
        assert_eq!(
            similar(&lib, "Another title", Some(written)),
            Some(plain),
            "{written}"
        );
    }
    let (comic, _) = add(&mut lib, dir.path(), "Saga", "76194134182700111");
    assert_eq!(
        similar(&lib, "Another title", Some("76194134182700111")),
        Some(comic)
    );
    // Text that isn't an ISBN says nothing about which book it is.
    add(&mut lib, dir.path(), "Emma", "unknown");
    assert_eq!(similar(&lib, "Another title", Some("unknown")), None);
}

#[test]
fn matching_sees_another_connections_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let app = Library::open(&root).unwrap();
    assert_eq!(similar(&app, "Dune", None), None);
    let mut cli = Library::open(&root).unwrap();
    let (id, _) = add(&mut cli, dir.path(), "Dune", "9780000000001");
    assert_eq!(similar(&app, "Dune", None), Some(id));
}

#[test]
fn a_list_carries_what_each_book_would_show_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let ids: Vec<BookId> = ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, title)| add(&mut lib, dir.path(), title, &i.to_string()).0)
        .collect();
    for (device, last_read, percent) in [("one", "2026-01-01", 10), ("two", "2026-02-01", 20)] {
        lib.record_reading(
            ids[0],
            &Reading {
                device_serial: device.to_owned().into(),
                status: ReadStatus::Reading,
                percent,
                last_read: Some(last_read.to_owned()),
                time_spent_secs: None,
                seen_at: "2026-03-01".to_owned(),
                chapter: None,
            },
        )
        .unwrap();
    }
    // One copied from a device, one made in the reader: both count.
    let copied = Annotation {
        id: "a".to_owned(),
        device_serial: "one".to_owned().into(),
        source: DeviceKind::Kobo,
        kind: AnnotationKind::Highlight,
        text: Some("A line".to_owned()),
        note: None,
        chapter: None,
        position: 1.0,
        created: None,
        modified: None,
        on_device: true,
        reader_location: None,
    };
    lib.sync_annotations(ids[1], &"one".into(), &[copied])
        .unwrap();
    let made = HighlightDraft {
        cfi: "epubcfi(/6/4!/4/2,/1:0,/1:9)".to_owned(),
        href: "c1.xhtml".to_owned(),
        fraction: 0.25,
        text: "Another line".to_owned(),
        note: None,
        color: HighlightColor::Blue,
    };
    lib.save_reader_highlight(ids[1], None, &made).unwrap();
    lib.save_reader_highlight(ids[2], None, &made).unwrap();
    let listed = lib.listed(lib.books().unwrap()).unwrap();
    assert_eq!(listed.len(), 3);
    for (entry, count) in [(ids[0], 0), (ids[1], 2), (ids[2], 1)] {
        let found = listed.iter().find(|e| e.book.id == entry).unwrap();
        assert_eq!(found.annotations, count);
    }
    for entry in listed {
        let id = entry.book.id;
        assert_eq!(entry.reading, lib.reading(id).unwrap());
        assert_eq!(entry.annotations, lib.highlight_count(id).unwrap());
        assert_eq!(entry.cover, lib.cover_file(id));
    }
}
