//! Repairing books and tuning up the library.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use parallax_core::enhance::{self, Accepted, DeviceClues};
use parallax_core::health::{Check, check_library};
use parallax_core::tune_up;
use parallax_epub::inspect;
use parallax_library::SnapshotOp;
use parallax_library::{Book, BookId, ImportOutcome, Library, MetadataField, MetadataOrigin};
use parallax_metadata::{Fetch, FetchError};
use parallax_types::MetadataSource;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// Imports a book whose only page is `body`.
fn add(library: &mut Library, dir: &Path, file: &str, title: &str, body: &str) -> Book {
    let opf = format!(
        r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:identifier id="uid">{file}</dc:identifier></metadata>
  <manifest><item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c1"/></spine>
</package>"#
    );
    let page = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body>{body}</body></html>"#
    );
    let path = dir.join(file);
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    for (name, text) in [
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        ("content.opf", &opf),
        ("text/c1.xhtml", &page),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    match library.import(&path).unwrap() {
        ImportOutcome::Added { book, .. } => book,
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("not imported: {other:?}"),
    }
}

fn broken(library: &mut Library) -> Vec<BookId> {
    check_library(library, |_, _| {})
        .unwrap()
        .into_iter()
        .filter(|f| f.check == Check::BrokenLinks)
        .flat_map(|f| f.book_ids)
        .collect()
}

const FIXABLE: &str = r#"<p><a href="wrong/c1.xhtml#n">Note</a></p>"#;
const LOST: &str = r#"<p>Plate</p><img src="plate.jpg"/><img src="other.jpg"/>"#;

#[test]
fn tuning_up_is_undone_by_one_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    let wrong = add(&mut library, dir.path(), "a.epub", "Wrong", FIXABLE);
    let lost = add(&mut library, dir.path(), "b.epub", "Lost", LOST);
    let fine = add(&mut library, dir.path(), "c.epub", "Fine", "<p>Text</p>");
    let mut edit = fine.edit();
    edit.tags = vec!["sci-fi".into(), "Space Opera".into()];
    library.update(fine.id, &edit).unwrap();
    let original = fs::read(library.book_file(wrong.id)).unwrap();

    let ids = [wrong.id, lost.id, fine.id];
    let found = tune_up::repairable(&mut library, &ids).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].book_id, found[0].counts.paths), (wrong.id, 1));
    assert_eq!(broken(&mut library), [lost.id, wrong.id]);

    let started = tune_up::start(&mut library, &found).unwrap();
    assert_eq!((started.repaired, started.retagged), (1, 1));
    // "Space Opera" only mentions a genre, so it isn't changed unasked.
    assert_eq!(
        library.book(fine.id).unwrap().tags,
        ["Science Fiction", "Space Opera"]
    );
    tune_up::save_found(
        &mut library,
        &[Accepted {
            authors: vec!["Ann Author".into()],
            author_sources: vec!["Open Library".into()],
            ..Accepted::none(fine.id)
        }],
        false,
    )
    .unwrap();
    let saved = library.book(fine.id).unwrap();
    assert_eq!(saved.authors, ["Ann Author"]);
    assert_eq!(
        saved.metadata_origins.get(&MetadataField::Authors),
        Some(&MetadataOrigin::Lookup(vec!["Open Library".into()]))
    );

    // What can't be put right is still reported; what was isn't.
    assert_eq!(broken(&mut library), [lost.id]);
    let out = dir.path().join("out.epub");
    library.export(wrong.id, &out).unwrap();
    assert!(inspect(&out).unwrap().broken_links.is_empty());
    assert_eq!(fs::read(library.book_file(wrong.id)).unwrap(), original);
    let repairable = tune_up::repairable(&mut library, &ids).unwrap();
    assert!(repairable.is_empty());

    let snapshots = library.snapshots();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].op, SnapshotOp::TuneUp);
    library.restore_snapshot(&snapshots[0].file).unwrap();
    assert!(!library.book(wrong.id).unwrap().repaired);
    let restored = library.book(fine.id).unwrap();
    assert!(restored.authors.is_empty());
    assert_eq!(restored.tags, ["sci-fi", "Space Opera"]);
}

#[test]
fn repairing_again_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    let book = add(&mut library, dir.path(), "a.epub", "Wrong", FIXABLE);
    let repaired = tune_up::repair(&mut library, &[book.id]).unwrap();
    assert!(repaired[0].repaired);
    assert_eq!(library.snapshots()[0].op, SnapshotOp::Repair);
    assert_eq!(library.snapshots()[0].detail.as_deref(), Some("1 book"));
    assert_eq!(tune_up::repair(&mut library, &[book.id]).unwrap(), repaired);
}

/// Answers for one title, from Open Library and, if `agree`, Apple Books too.
struct Catalog {
    agree: bool,
}

impl Fetch for Catalog {
    fn get(&self, url: &str, _: &[(&str, &str)]) -> Result<String, FetchError> {
        Ok(if url.contains("openlibrary") {
            r#"{"docs":[{"title":"The Fall","author_name":["Albert Camus"]}]}"#
        } else if url.contains("itunes") && self.agree {
            r#"{"results":[{"trackName":"The Fall","artistName":"Albert Camus"}]}"#
        } else {
            "{}"
        }
        .into())
    }
}

fn authors(library: &Library, book: &Book, agree: bool) -> Option<enhance::ProposedAuthors> {
    let books = [book.clone()];
    enhance::propose(
        &books,
        &enhance::options(library, &books),
        &Catalog { agree },
        &DeviceClues::default(),
        |_, _, _| {},
    )
    .remove(0)
    .authors
}

#[test]
fn an_author_is_only_sure_when_two_sources_agree() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    let book = add(
        &mut library,
        dir.path(),
        "a.epub",
        "The Fall",
        "<p>Text</p>",
    );
    let one = authors(&library, &book, false).unwrap();
    assert_eq!(one.names, ["Albert Camus"]);
    assert!(!one.confident);
    let two = authors(&library, &book, true).unwrap();
    assert!(two.confident);
    assert_eq!(
        two.sources,
        [MetadataSource::OpenLibrary, MetadataSource::AppleBooks]
    );

    // The file name counts as a second source.
    let named = add(
        &mut library,
        dir.path(),
        "The Fall - Albert Camus.epub",
        "The Fall",
        "<p>Another edition</p>",
    );
    let found = authors(&library, &named, false).unwrap();
    assert!(found.confident);
    assert_eq!(
        found.sources,
        [MetadataSource::OpenLibrary, MetadataSource::FileName]
    );
}

#[test]
fn the_rest_of_the_series_says_who_wrote_a_book() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    for (file, title, names) in [
        ("1.epub", "Saga 1", vec!["Ann Author", "A Studio"]),
        ("2.epub", "Saga 2", vec!["Ann Author"]),
        ("3.epub", "Saga 3", vec!["Unknown"]),
    ] {
        let book = add(&mut library, dir.path(), file, title, "<p>Text</p>");
        let mut edit = book.edit();
        edit.series = Some("Saga".into());
        edit.authors = names.into_iter().map(str::to_owned).collect();
        // As an import would, so the author stays open to lookups.
        library.update_from_import(book.id, &edit).unwrap();
    }
    let book = library
        .books()
        .unwrap()
        .into_iter()
        .find(|b| b.title == "Saga 3")
        .unwrap();
    let found = authors(&library, &book, false).unwrap();
    assert_eq!(found.names, ["Ann Author"]);
    assert!(found.confident);

    // A book that has its authors isn't offered others.
    let other = library
        .books()
        .unwrap()
        .into_iter()
        .find(|b| b.title == "Saga 2")
        .unwrap();
    assert!(authors(&library, &other, true).is_none());
}

#[test]
fn clean_tune_up_takes_no_snapshot_and_repaired_detail_lists_only_remaining() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    let clean = add(&mut library, dir.path(), "clean.epub", "Clean", "<p>Ok</p>");
    let started = tune_up::start(&mut library, &[]).unwrap();
    assert_eq!((started.repaired, started.retagged), (0, 0));
    assert!(library.snapshots().is_empty());

    // A book with both a fixable link and an unfixable missing picture.
    let mixed = add(
        &mut library,
        dir.path(),
        "mixed.epub",
        "Mixed",
        r#"<p><a href="wrong/c1.xhtml">Note</a></p><img src="plate.jpg"/><img src="other.jpg"/>"#,
    );
    let _ = clean;
    tune_up::repair(&mut library, &[mixed.id]).unwrap();
    let finding = check_library(&mut library, |_, _| {})
        .unwrap()
        .into_iter()
        .find(|f| f.check == Check::BrokenLinks && f.book_ids == [mixed.id])
        .unwrap();
    assert!(
        !finding.detail.contains("wrong/c1.xhtml"),
        "{}",
        finding.detail
    );
    assert!(finding.detail.contains("plate.jpg"), "{}", finding.detail);
}
