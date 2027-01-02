use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use parallax_epub::{Contributor, Epub, MetadataEdit};
use parallax_library::{
    BookId, CoverImage, Error, HighlightColor, ImportOutcome, Library, NewReading, ReaderPosition,
    SnapshotOp, file_hash, stage, stage_converted,
};
use parallax_types::ReadStatus;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb([200, 60, 40]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// An EPUB2 with the given metadata; `salt` changes the bytes without
/// changing the metadata.
fn epub(
    dir: &Path,
    name: &str,
    title: &str,
    creator: &str,
    isbn: Option<&str>,
    salt: &str,
) -> PathBuf {
    let isbn = isbn.map_or(String::new(), |i| {
        format!(r#"<dc:identifier opf:scheme="ISBN">{i}</dc:identifier>"#)
    });
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>{title}</dc:title>
    <dc:creator opf:role="aut">{creator}</dc:creator>
    <dc:identifier id="uid">urn:uuid:{salt}</dc:identifier>
    {isbn}
    <meta name="cover" content="cv"/>
  </metadata>
  <manifest><item id="cv" href="cover.png" media-type="image/png"/></manifest>
  <spine/>
</package>"#
    );
    let path = dir.join(name);
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.start_file(
        "mimetype",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    zip.start_file("META-INF/container.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
    zip.start_file("content.opf", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(opf.as_bytes()).unwrap();
    zip.start_file("cover.png", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&png(800, 1200)).unwrap();
    zip.finish().unwrap();
    path
}

fn added(outcome: ImportOutcome) -> (parallax_library::Book, Option<BookId>) {
    match outcome {
        ImportOutcome::Added {
            book,
            possible_duplicate_of,
        } => (book, possible_duplicate_of),
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("expected Added, got {other:?}"),
    }
}

#[test]
fn imports_with_normalised_metadata_and_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let src = epub(
        dir.path(),
        "pl.epub",
        "Paradise Lost",
        "Milton, John; Pullman, Philip;",
        Some("9780192806192"),
        "a",
    );

    let (book, dup) = added(lib.import(&src).unwrap());
    assert_eq!(book.title, "Paradise Lost");
    assert_eq!(book.authors, ["John Milton", "Philip Pullman"]);
    assert!(dup.is_none());
    assert!(book.has_cover);
    let thumb = image::open(lib.cover_file(book.id).unwrap()).unwrap();
    assert_eq!(thumb.height(), 600);
    // The stored original is byte-identical to the source.
    assert_eq!(
        fs::read(lib.book_file(book.id)).unwrap(),
        fs::read(&src).unwrap()
    );
}

#[test]
fn detects_exact_and_likely_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let a = epub(dir.path(), "a.epub", "Dune", "Frank Herbert", None, "a");
    let (first, _) = added(lib.import(&a).unwrap());

    // Same file again.
    match lib.import(&a).unwrap() {
        ImportOutcome::AlreadyInLibrary { book } => assert_eq!(book.id, first.id),
        other @ ImportOutcome::Added { .. } => panic!("{other:?}"),
    }
    // Different file, same work (punctuation/case differences).
    let b = epub(dir.path(), "b.epub", "DUNE.", "Herbert, Frank", None, "b");
    let (_, dup) = added(lib.import(&b).unwrap());
    assert_eq!(dup, Some(first.id));
    // Different work.
    let c = epub(
        dir.path(),
        "c.epub",
        "Dune Messiah",
        "Frank Herbert",
        None,
        "c",
    );
    assert!(added(lib.import(&c).unwrap()).1.is_none());
    assert_eq!(lib.books().unwrap().len(), 3);
}

#[test]
fn edits_are_exported_but_originals_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let src = epub(dir.path(), "a.epub", "Old Title", "Someone", None, "a");
    let (book, _) = added(lib.import(&src).unwrap());

    let updated = lib
        .update(
            book.id,
            &MetadataEdit {
                title: "  New Title ".into(),
                authors: vec!["Ann Author".into(), " ".into()],
                series: Some("Saga".into()),
                series_index: Some("2".into()),
                tags: vec!["Sci-Fi".into()],
                contributors: None,
            },
        )
        .unwrap();
    assert_eq!(updated.title, "New Title");
    assert_eq!(updated.authors, ["Ann Author"]);

    let out = dir.path().join("export.epub");
    lib.export(book.id, &out).unwrap();
    let m = Epub::open(&out).unwrap().metadata();
    assert_eq!(m.title.as_deref(), Some("New Title"));
    assert_eq!(m.series.as_deref(), Some("Saga"));
    assert_eq!(m.tags, ["Sci-Fi"]);
    assert_eq!(
        fs::read(lib.book_file(book.id)).unwrap(),
        fs::read(&src).unwrap()
    );

    assert!(matches!(
        lib.update(
            book.id,
            &MetadataEdit {
                title: " ".into(),
                ..Default::default()
            }
        ),
        Err(Error::EmptyTitle)
    ));
}

#[test]
fn persists_and_removes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let id = {
        let mut lib = Library::open(&root).unwrap();
        let (book, _) = added(
            lib.import(&epub(
                dir.path(),
                "a.epub",
                "Emma",
                "Jane Austen",
                None,
                "a",
            ))
            .unwrap(),
        );
        lib.record_device_copy(
            book.id,
            &"N123".into(),
            &"KEpub/Emma - Jane Austen.kepub.epub".into(),
            &"file:///mnt/onboard/KEpub/Emma - Jane Austen.kepub.epub".into(),
        )
        .unwrap();
        book.id
    };
    let mut lib = Library::open(&root).unwrap();
    assert_eq!(lib.books().unwrap()[0].title, "Emma");
    assert_eq!(lib.device_copies(&"N123".into()).unwrap()[0].book_id, id);

    lib.remove(id).unwrap();
    assert!(lib.books().unwrap().is_empty());
    assert!(lib.device_copies(&"N123".into()).unwrap().is_empty());
    assert!(!lib.book_file(id).exists());
}

#[test]
fn failed_import_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let bad = dir.path().join("bad.epub");
    fs::write(&bad, b"not a zip").unwrap();
    assert!(lib.import(&bad).is_err());
    assert!(lib.books().unwrap().is_empty());
    assert_eq!(
        fs::read_dir(dir.path().join("lib/books")).unwrap().count(),
        0
    );
}

#[test]
fn custom_cover_is_used_on_export_and_can_be_reset() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let (book, _) = added(
        lib.import(&epub(
            dir.path(),
            "a.epub",
            "Dune",
            "Frank Herbert",
            None,
            "a",
        ))
        .unwrap(),
    );
    let original_thumb = fs::read(lib.cover_file(book.id).unwrap()).unwrap();

    // A tall JPEG gets capped to the Kobo screen height.
    let tall = {
        let img = image::RgbImage::from_pixel(1400, 2100, image::Rgb([10, 120, 200]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    };
    let updated = lib.set_cover(book.id, &tall).unwrap();
    assert!(updated.custom_cover && updated.has_cover);
    assert_ne!(
        fs::read(lib.cover_file(book.id).unwrap()).unwrap(),
        original_thumb
    );

    let out = dir.path().join("out.epub");
    lib.export(book.id, &out).unwrap();
    let cover = Epub::open(&out).unwrap().cover().unwrap().unwrap();
    // The fixture's cover is a PNG, so the replacement is re-encoded to PNG
    // and swapped in place.
    assert_eq!(cover.media_type, "image/png");
    let img = image::load_from_memory(&cover.data).unwrap();
    assert_eq!((img.width(), img.height()), (1120, 1680));

    let reset = lib.reset_cover(book.id).unwrap();
    assert!(!reset.custom_cover && reset.has_cover);
    assert_eq!(
        fs::read(lib.cover_file(book.id).unwrap()).unwrap(),
        original_thumb
    );
    assert!(matches!(
        lib.set_cover(book.id, b"not an image"),
        Err(Error::BadImage(_))
    ));
}

#[test]
fn stores_rules() {
    use parallax_library::{RuleDraft, RuleKind};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let saved = {
        let lib = Library::open(&root).unwrap();
        let rule = lib
            .save_rule(
                None,
                &RuleDraft {
                    kind: RuleKind::Series,
                    enabled: true,
                    min_books: 0,
                    prefix: "Series: ".into(),
                },
            )
            .unwrap();
        assert_eq!(rule.min_books, 1, "at least one book");
        lib.save_rule(
            Some(rule.id),
            &RuleDraft {
                kind: rule.kind,
                enabled: false,
                min_books: rule.min_books,
                prefix: rule.prefix.clone(),
            },
        )
        .unwrap()
    };
    let lib = Library::open(&root).unwrap();
    assert_eq!(lib.rules().unwrap(), std::slice::from_ref(&saved));
    assert!(!lib.rules().unwrap()[0].enabled);
    lib.delete_rule(saved.id).unwrap();
    assert!(lib.rules().unwrap().is_empty());
    let gone = RuleDraft {
        kind: RuleKind::Series,
        enabled: true,
        min_books: 1,
        prefix: String::new(),
    };
    assert!(matches!(
        lib.save_rule(Some(saved.id), &gone),
        Err(Error::RuleNotFound(id)) if id == saved.id
    ));
    assert!(lib.rules().unwrap().is_empty());
}

#[test]
fn contributors_are_stored_edited_exported_and_backfilled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let mut lib = Library::open(&root).unwrap();
    let src = epub(dir.path(), "a.epub", "Title", "Ann Author", None, "c1");
    let (book, _) = added(lib.import(&src).unwrap());
    assert_eq!(book.contributors, Some(vec![]));

    let tom = Contributor {
        name: "Tom Translator".into(),
        role: "trl".into(),
    };
    let mut edit = book.edit();
    edit.contributors = Some(vec![
        Contributor {
            name: " Tom Translator ".into(),
            role: "TRL".into(),
        },
        Contributor {
            name: "  ".into(),
            role: "ill".into(),
        },
    ]);
    let updated = lib.update(book.id, &edit).unwrap();
    assert_eq!(updated.contributors, Some(vec![tom.clone()]));
    // An edit without contributors (e.g. from an older client) keeps them.
    let mut edit = updated.edit();
    edit.contributors = None;
    edit.title = "Retitled".into();
    assert_eq!(
        lib.update(book.id, &edit).unwrap().contributors,
        Some(vec![tom.clone()])
    );

    let out = dir.path().join("out.epub");
    lib.export(book.id, &out).unwrap();
    assert_eq!(
        Epub::open(&out).unwrap().metadata().contributors,
        std::slice::from_ref(&tom)
    );

    // A library from before contributors were tracked reads them on open.
    fs::copy(&out, lib.book_file(book.id)).unwrap();
    drop(lib);
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute("UPDATE books SET contributors = NULL", [])
        .unwrap();
    let lib = Library::open(&root).unwrap();
    assert_eq!(lib.book(book.id).unwrap().contributors, Some(vec![tom]));
}

#[test]
fn cover_quality_follows_the_kobo_screen_height() {
    use parallax_library::{CUSTOM_COVER_MAX_HEIGHT, CoverQuality};
    assert_eq!(CoverQuality::of_height(1199), CoverQuality::Low);
    assert_eq!(CoverQuality::of_height(1200), CoverQuality::Decent);
    // The upscaler refuses from this height, so "excellent" must start here.
    assert_eq!(
        CoverQuality::of_height(CUSTOM_COVER_MAX_HEIGHT - 1),
        CoverQuality::Decent
    );
    assert_eq!(
        CoverQuality::of_height(CUSTOM_COVER_MAX_HEIGHT),
        CoverQuality::Excellent
    );
}

#[test]
fn upscaled_covers_are_remembered_until_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let (book, _) = added(
        lib.import(&epub(
            dir.path(),
            "a.epub",
            "Dune",
            "Frank Herbert",
            None,
            "a",
        ))
        .unwrap(),
    );
    let jpeg = |width, height| {
        let img = image::RgbImage::from_pixel(width, height, image::Rgb([10, 120, 200]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    };

    // Before any change the source is the EPUB's own cover, not the thumbnail.
    let original = Epub::open(lib.book_file(book.id))
        .unwrap()
        .cover()
        .unwrap()
        .unwrap();
    assert_eq!(lib.cover_source(book.id).unwrap().unwrap(), original.data);

    let upscale = CoverImage::read(&jpeg(40, 60)).unwrap();
    let upscaled = lib.store_cover(book.id, &upscale, true).unwrap();
    assert!(upscaled.custom_cover && upscaled.cover_upscaled);
    assert_eq!(lib.book(book.id).unwrap(), upscaled);
    assert_eq!(lib.cover_size(book.id), Some((40, 60)));

    let replaced = lib.set_cover(book.id, &jpeg(20, 30)).unwrap();
    assert!(replaced.custom_cover && !replaced.cover_upscaled);
    let source = lib.cover_source(book.id).unwrap().unwrap();
    let source = image::load_from_memory(&source).unwrap();
    assert_eq!((source.width(), source.height()), (20, 30));

    lib.store_cover(book.id, &upscale, true).unwrap();
    let reset = lib.reset_cover(book.id).unwrap();
    assert!(!reset.custom_cover && !reset.cover_upscaled);
}

/// An EPUB with a publication date and a chapter of 600 words.
fn long_epub(dir: &Path) -> PathBuf {
    let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Long</dc:title>
    <dc:identifier id="uid">urn:uuid:long</dc:identifier>
    <dc:date>1965-08-01</dc:date>
  </metadata>
  <manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c1"/></spine>
</package>"#;
    let path = dir.join("long.epub");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, data) in [
        (
            "META-INF/container.xml",
            r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        ("content.opf", opf.to_owned()),
        ("c1.xhtml", format!("<body>{}</body>", "word ".repeat(600))),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn length_and_publication_date_are_stored_and_backfilled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let mut lib = Library::open(&root).unwrap();
    let (book, _) = added(lib.import(&long_epub(dir.path())).unwrap());
    assert_eq!(book.published.as_deref(), Some("1965-08-01"));
    assert_eq!(book.words, Some(600));
    assert_eq!(book.pages, Some(2));
    assert!(book.pages_estimated);

    // A library from before these were tracked reads them on open.
    drop(lib);
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute(
            "UPDATE books SET published = NULL, words = NULL, pages = NULL",
            [],
        )
        .unwrap();
    let lib = Library::open(&root).unwrap();
    let book = lib.book(book.id).unwrap();
    assert_eq!(book.published.as_deref(), Some("1965-08-01"));
    assert_eq!(book.words, Some(600));
    assert_eq!(book.pages, Some(2));
}

mod snapshots {
    use super::*;

    fn add(lib: &mut Library, dir: &Path, title: &str) -> BookId {
        let file = format!("{title}.epub");
        let path = epub(dir, &file, title, "An Author", None, title);
        added(lib.import(&path).unwrap()).0.id
    }

    fn titles(lib: &Library) -> Vec<String> {
        let mut titles: Vec<String> = lib.books().unwrap().into_iter().map(|b| b.title).collect();
        titles.sort();
        titles
    }

    #[test]
    fn failed_book_removal_keeps_the_book_and_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let mut lib = Library::open(&root).unwrap();
        let id = add(&mut lib, dir.path(), "Dune");
        let book_file = lib.book_file(id);
        // A regular file in the way of the holding directory forces an I/O error.
        fs::write(root.join("removed"), b"blocked").unwrap();

        assert!(lib.remove(id).is_err());
        assert_eq!(lib.book(id).unwrap().id, id);
        assert!(book_file.is_file());
    }

    #[test]
    fn going_back_brings_a_removed_book_back_with_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let id = add(&mut lib, dir.path(), "Dune");
        let bytes = fs::read(lib.book_file(id)).unwrap();

        lib.snapshot(SnapshotOp::Remove, Some("Dune")).unwrap();
        lib.remove(id).unwrap();
        assert!(lib.books().unwrap().is_empty());
        assert!(!lib.book_file(id).exists());

        let snapshot = lib.snapshots()[0].clone();
        assert_eq!(snapshot.op, SnapshotOp::Remove);
        assert_eq!(snapshot.detail.as_deref(), Some("Dune"));
        assert_eq!(snapshot.books, 1);

        let outcome = lib.restore_snapshot(&snapshot.file).unwrap();
        assert_eq!(outcome.restored, 1);
        assert_eq!(titles(&lib), ["Dune"]);
        assert_eq!(fs::read(lib.book_file(id)).unwrap(), bytes);
    }

    #[test]
    fn going_back_undoes_edits_and_can_itself_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let id = add(&mut lib, dir.path(), "Dune");
        let snapshot = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        let file = snapshot.file_name().unwrap().to_string_lossy().into_owned();

        let mut edit = lib.book(id).unwrap().edit();
        edit.title = "Edited".into();
        lib.update(id, &edit).unwrap();

        let outcome = lib.restore_snapshot(&file).unwrap();
        assert_eq!(titles(&lib), ["Dune"]);
        lib.restore_snapshot(&outcome.safety_snapshot).unwrap();
        assert_eq!(titles(&lib), ["Edited"]);
    }

    #[test]
    fn books_added_since_are_set_aside_and_can_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        add(&mut lib, dir.path(), "Dune");
        let file = lib.snapshot(SnapshotOp::Calibre, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();
        let later = add(&mut lib, dir.path(), "Hyperion");

        let outcome = lib.restore_snapshot(&file).unwrap();
        assert_eq!(outcome.set_aside, 1);
        assert_eq!(titles(&lib), ["Dune"]);
        assert!(!lib.book_file(later).exists());

        let undone = lib.restore_snapshot(&outcome.safety_snapshot).unwrap();
        assert_eq!(undone.restored, 1);
        assert_eq!(titles(&lib), ["Dune", "Hyperion"]);
        assert!(lib.book_file(later).exists());
    }

    #[test]
    fn a_reused_id_gets_each_book_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let id = add(&mut lib, dir.path(), "Dune");
        let bytes = fs::read(lib.book_file(id)).unwrap();
        let file = lib.snapshot(SnapshotOp::Remove, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();
        lib.remove(id).unwrap();
        // As older versions did.
        lib.set_setting("highest_book_id", None).unwrap();
        let reused = add(&mut lib, dir.path(), "A much longer title than the first");
        assert_eq!(reused, id);

        lib.restore_snapshot(&file).unwrap();
        assert_eq!(titles(&lib), ["Dune"]);
        assert_eq!(fs::read(lib.book_file(id)).unwrap(), bytes);
    }

    #[test]
    fn a_reused_id_with_a_file_of_the_same_size_isnt_mistaken_for_the_book() {
        // Zeros after a zip's end are ignored, and make the sizes equal.
        fn add_padded(lib: &mut Library, dir: &Path, title: &str) -> (BookId, Vec<u8>) {
            let file = format!("{title}.epub");
            let path = epub(dir, &file, title, "An Author", None, title);
            let padded = File::options().write(true).open(&path).unwrap();
            padded.set_len(8192).unwrap();
            let id = added(lib.import(&path).unwrap()).0.id;
            (id, fs::read(lib.book_file(id)).unwrap())
        }

        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let (id, first) = add_padded(&mut lib, dir.path(), "Dune");
        let file = lib.snapshot(SnapshotOp::Remove, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();
        lib.remove(id).unwrap();
        // As older versions did.
        lib.set_setting("highest_book_id", None).unwrap();
        let (reused, second) = add_padded(&mut lib, dir.path(), "Emma");
        assert_eq!(reused, id);
        assert_eq!(first.len(), second.len());
        assert_ne!(first, second);

        let outcome = lib.restore_snapshot(&file).unwrap();
        assert_eq!(titles(&lib), ["Dune"]);
        assert_eq!(fs::read(lib.book_file(id)).unwrap(), first);
        assert_eq!((outcome.restored, outcome.set_aside), (1, 1));

        lib.restore_snapshot(&outcome.safety_snapshot).unwrap();
        assert_eq!(titles(&lib), ["Emma"]);
        assert_eq!(fs::read(lib.book_file(id)).unwrap(), second);
    }

    /// A converted book's hash is of the file it was made from, not of the one
    /// kept, so its folder can't be recognised by hashing what's in it.
    #[test]
    fn going_back_keeps_a_converted_books_file_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let converted = epub(dir.path(), "a.epub", "Dune", "An Author", None, "a");
        let original = dir.path().join("a.azw3");
        fs::write(&original, b"the original").unwrap();
        let hash = file_hash(&original).unwrap();
        let staged = stage_converted(&mut lib, &converted, &original, hash).unwrap();
        let id = added(staged.add_to(&mut lib).unwrap()).0.id;
        let file = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();

        let outcome = lib.restore_snapshot(&file).unwrap();
        assert!(outcome.lost.is_empty());
        assert_eq!((outcome.restored, outcome.set_aside), (0, 0));
        assert!(lib.book_file(id).is_file());
    }

    #[test]
    fn settings_survive_going_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path().join("lib")).unwrap();
        let file = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();
        lib.set_setting("key", Some("value")).unwrap();

        lib.restore_snapshot(&file).unwrap();
        assert_eq!(lib.setting("key").unwrap().as_deref(), Some("value"));
    }

    #[test]
    fn a_book_whose_files_are_gone_is_reported_not_left_broken() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let mut lib = Library::open(&root).unwrap();
        let id = add(&mut lib, dir.path(), "Dune");
        let file = lib.snapshot(SnapshotOp::Remove, None).unwrap();
        let file = file.file_name().unwrap().to_string_lossy().into_owned();
        lib.remove(id).unwrap();
        fs::remove_dir_all(root.join("removed")).unwrap();

        let outcome = lib.restore_snapshot(&file).unwrap();
        assert_eq!(outcome.lost, ["Dune"]);
        assert!(lib.books().unwrap().is_empty());
    }

    #[test]
    fn refuses_damaged_or_unknown_snapshots_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let mut lib = Library::open(&root).unwrap();
        add(&mut lib, dir.path(), "Dune");
        let path = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        fs::write(&path, b"not a database").unwrap();

        assert!(lib.snapshots()[0].blocked.is_some());
        for name in [file.as_str(), "library-none.sqlite", "../library.sqlite"] {
            assert!(matches!(
                lib.restore_snapshot(name),
                Err(Error::CannotRestore(_))
            ));
        }
        assert_eq!(titles(&lib), ["Dune"]);
    }

    #[test]
    fn keeps_a_limited_number_of_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path().join("lib")).unwrap();
        for _ in 0..parallax_library::SNAPSHOTS_KEPT + 3 {
            lib.snapshot(SnapshotOp::Tidy, None).unwrap();
        }
        assert_eq!(lib.snapshots().len(), parallax_library::SNAPSHOTS_KEPT);
    }
}

#[test]
fn reader_positions_are_kept_clamped_and_go_with_the_book() {
    use parallax_library::ReaderPosition;

    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let book = epub(dir.path(), "a.epub", "Emma", "Jane Austen", None, "a");
    let (book, _) = added(lib.import(&book).unwrap());
    let id = book.id;
    assert_eq!(lib.reader_position(id).unwrap(), None);

    let position = ReaderPosition {
        href: "OEBPS/one.xhtml".into(),
        cfi: "epubcfi(/6/2!/4/2/1:0)".into(),
        fraction: 2.0,
        quote: Some("It was".into()),
    };
    lib.set_reader_position(id, &position).unwrap();
    let saved = lib.reader_position(id).unwrap().unwrap();
    assert_eq!(saved.fraction, 1.0);
    assert_eq!(saved.cfi, position.cfi);

    lib.remove(id).unwrap();
    assert_eq!(lib.reader_position(id).unwrap(), None);
}

#[test]
fn reader_highlights_stay_with_their_own_book() {
    use parallax_library::HighlightDraft;

    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let a = epub(dir.path(), "a.epub", "Emma", "Jane Austen", None, "a");
    let b = epub(dir.path(), "b.epub", "Persuasion", "Jane Austen", None, "b");
    let (a, _) = added(lib.import(&a).unwrap());
    let (b, _) = added(lib.import(&b).unwrap());
    let draft = |fraction: f64, text: &str| HighlightDraft {
        cfi: format!("epubcfi(/6/2!/4/{text})"),
        href: "one.xhtml".into(),
        fraction,
        text: text.into(),
        note: Some("  ".into()),
        color: HighlightColor::Yellow,
    };

    let later = lib
        .save_reader_highlight(a.id, None, &draft(0.6, "later"))
        .unwrap();
    let earlier = lib
        .save_reader_highlight(a.id, None, &draft(2.0, "end"))
        .unwrap();
    lib.save_reader_highlight(a.id, None, &draft(0.1, "start"))
        .unwrap();
    assert_eq!(later.note, None, "a blank note is no note");
    assert_eq!(earlier.fraction, 1.0);
    let texts = |lib: &Library, id| -> Vec<String> {
        lib.reader_highlights(id)
            .unwrap()
            .into_iter()
            .map(|h| h.text)
            .collect()
    };
    assert_eq!(texts(&lib, a.id), ["start", "later", "end"]);

    let mut edit = draft(0.6, "later");
    edit.note = Some("Remember this".into());
    edit.color = HighlightColor::Blue;
    let edited = lib
        .save_reader_highlight(a.id, Some(later.id), &edit)
        .unwrap();
    assert_eq!(edited.note.as_deref(), Some("Remember this"));
    assert_eq!(edited.created_at, later.created_at);

    // Another book's window can't change or remove it.
    assert!(matches!(
        lib.save_reader_highlight(b.id, Some(later.id), &edit),
        Err(Error::HighlightNotFound(_))
    ));
    lib.delete_reader_highlight(b.id, later.id).unwrap();
    assert_eq!(texts(&lib, a.id).len(), 3);
    assert!(texts(&lib, b.id).is_empty());

    lib.delete_reader_highlight(a.id, later.id).unwrap();
    assert_eq!(texts(&lib, a.id), ["start", "end"]);
    lib.remove(a.id).unwrap();
    assert!(texts(&lib, a.id).is_empty());
}

/// A library with one book in it.
fn with_a_book(dir: &Path) -> (Library, BookId) {
    let mut lib = Library::open(dir.join("lib")).unwrap();
    let path = epub(dir, "a.epub", "Dune", "Frank Herbert", None, "a");
    let id = added(lib.import(&path).unwrap()).0.id;
    (lib, id)
}

fn retitle(lib: &mut Library, id: BookId, title: &str) {
    let mut edit = lib.book(id).unwrap().edit();
    edit.title = title.into();
    lib.update(id, &edit).unwrap();
}

fn out_of_date(lib: &Library, id: BookId) -> bool {
    let copies = lib.device_copies(&"KOBO".into()).unwrap();
    copies[0].is_behind(&lib.book(id).unwrap().modified_at)
}

#[test]
fn a_copy_records_the_state_of_the_book_it_was_made_from() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());

    let source = lib.source(id).unwrap();
    assert!(
        lib.record_sent(
            &source.version(),
            &"KOBO".into(),
            &"a".into(),
            &"a".into(),
            None
        )
        .unwrap()
    );
    assert!(!out_of_date(&lib, id));

    // Edited while the copy was being made, even within the same second.
    let source = lib.source(id).unwrap();
    retitle(&mut lib, id, "Dune Messiah");
    assert_eq!(source.book.title, "Dune");
    assert!(
        lib.record_sent(
            &source.version(),
            &"KOBO".into(),
            &"a".into(),
            &"a".into(),
            None
        )
        .unwrap()
    );
    assert!(out_of_date(&lib, id));

    // Tags aren't shown on devices, so tidying them doesn't count.
    let source = lib.source(id).unwrap();
    lib.retag(id, &["Fantasy".to_owned()]).unwrap();
    lib.record_sent(
        &source.version(),
        &"KOBO".into(),
        &"a".into(),
        &"a".into(),
        None,
    )
    .unwrap();
    assert!(!out_of_date(&lib, id));
}

/// Sets a saved time as though it was written before the clock was set back, or
/// in the very millisecond that is now.
fn set_time(dir: &Path, sql: &str, time: &str) {
    let db = rusqlite::Connection::open(dir.join("lib/library.sqlite")).unwrap();
    assert_eq!(db.execute(sql, [time]).unwrap(), 1);
}

fn send(lib: &mut Library, id: BookId) {
    let source = lib.source(id).unwrap();
    let copy = (&"KOBO".into(), &"a".into(), &"a".into());
    assert!(
        lib.record_sent(&source.version(), copy.0, copy.1, copy.2, None)
            .unwrap()
    );
}

#[test]
fn every_edit_is_stamped_later_than_the_one_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    set_time(
        dir.path(),
        "UPDATE books SET modified_at = ?1",
        "2999-01-01T00:00:00.000Z",
    );
    let modified = |lib: &Library| lib.book(id).unwrap().modified_at;

    retitle(&mut lib, id, "Dune Messiah");
    assert_eq!(modified(&lib), "2999-01-01T00:00:00.001Z");
    lib.set_repaired(id, true).unwrap();
    assert_eq!(modified(&lib), "2999-01-01T00:00:00.002Z");
    lib.set_cover(id, &png(30, 40)).unwrap();
    assert_eq!(modified(&lib), "2999-01-01T00:00:00.003Z");
    lib.reset_cover(id).unwrap();
    assert_eq!(modified(&lib), "2999-01-01T00:00:00.004Z");

    // A time from an older version, to the second, stands for all of it.
    set_time(
        dir.path(),
        "UPDATE books SET modified_at = ?1",
        "2999-01-01T00:00:00Z",
    );
    retitle(&mut lib, id, "Dune");
    assert_eq!(modified(&lib), "2999-01-01T00:00:01.000Z");
}

#[test]
fn an_edit_after_a_send_leaves_the_copy_out_of_date_whatever_the_clock_says() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    send(&mut lib, id);
    set_time(
        dir.path(),
        "UPDATE device_copies SET sent_at = ?1",
        "2999-01-01T00:00:00.000Z",
    );
    retitle(&mut lib, id, "Dune Messiah");
    assert!(out_of_date(&lib, id));

    // Sent again before the clock has caught up, it's up to date.
    send(&mut lib, id);
    assert!(!out_of_date(&lib, id));
    lib.record_device_copy(id, &"KOBO".into(), &"a".into(), &"a".into())
        .unwrap();
    assert!(!out_of_date(&lib, id));

    // And an edit made then counts again.
    retitle(&mut lib, id, "Children of Dune");
    assert!(out_of_date(&lib, id));
}

#[test]
fn a_copy_sent_before_going_back_to_a_snapshot_is_out_of_date() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    lib.snapshot(SnapshotOp::Tidy, None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    retitle(&mut lib, id, "Dune Messiah");
    let version = lib.source(id).unwrap().version();
    let snapshot = lib.snapshots()[0].file.clone();
    lib.restore_snapshot(&snapshot).unwrap();
    assert!(
        lib.record_sent(&version, &"KOBO".into(), &"a".into(), &"a".into(), None)
            .unwrap()
    );
    assert!(out_of_date(&lib, id));
}

/// A file name [`Library::restore_snapshot`] takes, for a snapshot taken now.
/// Waits, so that what follows is stamped later.
fn snapshot_now(lib: &Library) -> String {
    let path = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn on_kobo(lib: &Library) -> Vec<BookId> {
    let copies = lib.device_copies(&"KOBO".into()).unwrap();
    copies.into_iter().map(|copy| copy.book_id).collect()
}

fn report(lib: &Library, id: BookId, status: ReadStatus, percent: u8) {
    let reading = NewReading {
        device_serial: "KOBO".into(),
        status,
        percent,
        last_read: None,
        time_spent_secs: None,
        chapter: Some("chapter".into()),
    };
    lib.record_reading(id, &reading).unwrap();
}

#[test]
fn going_back_past_an_update_of_a_copy_leaves_it_out_of_date() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    send(&mut lib, id);
    let before = snapshot_now(&lib);
    retitle(&mut lib, id, "Dune Messiah");
    send(&mut lib, id);
    let safety = lib.restore_snapshot(&before).unwrap().safety_snapshot;
    assert!(out_of_date(&lib, id));

    // Undone, the copy matches again.
    lib.restore_snapshot(&safety).unwrap();
    assert!(!out_of_date(&lib, id));
}

#[test]
fn going_back_past_an_edit_that_wasnt_sent_leaves_the_copy_up_to_date() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    send(&mut lib, id);
    let before = snapshot_now(&lib);
    retitle(&mut lib, id, "Dune Messiah");
    lib.restore_snapshot(&before).unwrap();
    assert!(!out_of_date(&lib, id));
}

#[test]
fn a_book_first_sent_after_a_snapshot_stays_on_the_device() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let before = snapshot_now(&lib);
    send(&mut lib, id);
    lib.restore_snapshot(&before).unwrap();
    assert_eq!(on_kobo(&lib), [id]);
    assert!(!out_of_date(&lib, id));
}

#[test]
fn a_copy_removed_from_the_device_since_a_snapshot_stays_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    send(&mut lib, id);
    let before = snapshot_now(&lib);
    lib.remove_device_copy(id, &"KOBO".into()).unwrap();
    lib.restore_snapshot(&before).unwrap();
    assert!(on_kobo(&lib).is_empty());
}

#[test]
fn a_book_brought_back_keeps_the_copy_it_was_removed_with() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let before_sending = snapshot_now(&lib);
    send(&mut lib, id);
    let before_editing = snapshot_now(&lib);
    retitle(&mut lib, id, "Dune Messiah");
    send(&mut lib, id);
    report(&lib, id, ReadStatus::Reading, 60);
    lib.remove(id).unwrap();

    lib.restore_snapshot(&before_editing).unwrap();
    assert_eq!(on_kobo(&lib), [id]);
    assert!(out_of_date(&lib, id));
    let reading = lib.reading_on(id, &"KOBO".into()).unwrap().unwrap();
    assert_eq!(reading.percent, 60);

    // And again, to before it was ever sent.
    lib.remove(id).unwrap();
    lib.restore_snapshot(&before_sending).unwrap();
    assert_eq!(on_kobo(&lib), [id]);
    assert!(out_of_date(&lib, id));
}

#[test]
fn going_back_keeps_what_devices_last_said_and_your_place() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let place = |fraction| ReaderPosition {
        href: "c1.xhtml".into(),
        cfi: "cfi".into(),
        fraction,
        quote: None,
    };
    send(&mut lib, id);
    report(&lib, id, ReadStatus::Reading, 30);
    lib.set_reader_position(id, &place(0.3)).unwrap();
    let before = snapshot_now(&lib);
    report(&lib, id, ReadStatus::Unread, 0);
    lib.set_reader_position(id, &place(0.8)).unwrap();
    lib.restore_snapshot(&before).unwrap();

    // Nothing left over that could be put back on the Kobo.
    assert_eq!(lib.saved_position(id).unwrap(), None);
    let reading = lib.reading_on(id, &"KOBO".into()).unwrap().unwrap();
    assert_eq!(reading.status, ReadStatus::Unread);
    assert_eq!(lib.reader_position(id).unwrap(), Some(place(0.8)));
}

#[test]
fn no_copy_is_recorded_for_a_book_that_has_gone_or_its_ids_next_owner() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let version = lib.source(id).unwrap().version();
    lib.remove(id).unwrap();
    assert!(
        !lib.record_sent(&version, &"KOBO".into(), &"a".into(), &"a".into(), None)
            .unwrap()
    );
    // As older versions did.
    lib.set_setting("highest_book_id", None).unwrap();
    let other = epub(dir.path(), "b.epub", "Emma", "Jane Austen", None, "b");
    let (other, _) = added(lib.import(&other).unwrap());
    assert_eq!(other.id, id, "the id is reused");
    assert!(
        !lib.record_sent(&version, &"KOBO".into(), &"a".into(), &"a".into(), None)
            .unwrap()
    );
    assert!(lib.device_copies(&"KOBO".into()).unwrap().is_empty());
}

#[test]
fn an_id_means_one_book_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let key = lib.key(id);
    let snapshot = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
    let snapshot = snapshot.file_name().unwrap().to_string_lossy().into_owned();
    lib.remove(id).unwrap();
    let add = |lib: &mut Library, name: &str| {
        let path = epub(dir.path(), name, name, "Jane Austen", None, name);
        added(lib.import(&path).unwrap()).0.id
    };
    let emma = add(&mut lib, "Emma");
    assert!(emma > id);
    assert!(matches!(lib.source_of(&key), Err(Error::NotFound(gone)) if gone == id));

    // Going back would give ids back, so it waits for whoever carries them;
    // removing a book doesn't.
    let hold = lib.hold_ids();
    assert!(matches!(
        lib.restore_snapshot(&snapshot),
        Err(Error::CannotRestore(_))
    ));
    lib.remove(emma).unwrap();
    drop(hold);
    lib.restore_snapshot(&snapshot).unwrap();
    assert_eq!(lib.source_of(&key).unwrap().book.title, "Dune");
    // Nor are the ids of books the snapshot never knew given out again, or of
    // ones another process added and this one removed.
    let elsewhere = add(&mut Library::open(lib.root()).unwrap(), "Sanditon");
    lib.remove(elsewhere).unwrap();
    let susan = add(&mut lib, "Lady Susan");
    assert!(susan > elsewhere);

    // Nor after everything has gone and the library is opened again.
    for book in lib.books().unwrap() {
        lib.remove(book.id).unwrap();
    }
    let root = lib.root().to_owned();
    drop(lib);
    let mut lib = Library::open(root).unwrap();
    let watsons = add(&mut lib, "The Watsons");
    assert!(watsons > susan);
    // A library from before the highest id was kept starts from its books.
    lib.set_setting("highest_book_id", None).unwrap();
    lib.remove(watsons).unwrap();
    assert!(add(&mut lib, "Catharine") > watsons);
    assert!(add(&mut lib, "Persuasion") > emma);
}

#[test]
fn a_book_being_read_stays_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let snapshot = lib.snapshot(SnapshotOp::Tidy, None).unwrap();
    let snapshot = snapshot.file_name().unwrap().to_str().unwrap().to_owned();
    let source = lib.source(id).unwrap();
    assert!(matches!(lib.remove(id), Err(Error::InUse(title)) if title == "Dune"));
    assert!(matches!(
        lib.restore_snapshot(&snapshot),
        Err(Error::CannotRestore(_))
    ));
    let out = dir.path().join("out.epub");
    source.export(&out, None).unwrap();
    assert_eq!(
        Epub::open(&out).unwrap().metadata().title.as_deref(),
        Some("Dune")
    );

    // Whoever wants to move the file can wait for it, without the library.
    let holds = lib.file_holds();
    assert!(
        holds.any(Some(&[id])) && holds.any(None) && !holds.any(Some(&[BookId::new(id.get() + 1)]))
    );
    std::thread::scope(|s| {
        let waiting = s.spawn(|| holds.wait(Some(&[id])));
        drop(source);
        waiting.join().unwrap();
    });
    let all = lib.hold_all_files();
    assert!(lib.remove(id).is_err());
    drop(all);
    lib.remove(id).unwrap();
}

#[test]
fn the_same_file_read_twice_at_once_is_added_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let mut lib = Library::open(&root).unwrap();
    let path = epub(dir.path(), "a.epub", "Dune", "Frank Herbert", None, "a");
    let similar = epub(dir.path(), "b.epub", "DUNE", "Frank Herbert", None, "b");
    let first = stage(&mut lib, &path).unwrap();
    let second = stage(&mut lib, &path).unwrap();
    let similar = stage(&mut lib, &similar).unwrap();
    let (book, _) = added(first.add_to(&mut lib).unwrap());
    let ImportOutcome::AlreadyInLibrary { book: same } = second.add_to(&mut lib).unwrap() else {
        panic!("added twice")
    };
    assert_eq!(same.id, book.id);
    let (_, duplicate_of) = added(similar.add_to(&mut lib).unwrap());
    assert_eq!(duplicate_of, Some(book.id));
    assert_eq!(lib.books().unwrap().len(), 2);
    // Nothing is left of the copies made along the way.
    assert_eq!(fs::read_dir(root.join("importing")).unwrap().count(), 0);
    let kept = fs::read(lib.book_file(book.id)).unwrap();
    assert_eq!(kept, fs::read(&path).unwrap());
}

#[test]
fn a_file_whose_book_goes_before_it_is_added_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id) = with_a_book(dir.path());
    let staged = stage(&mut lib, &dir.path().join("a.epub")).unwrap();
    lib.remove(id).unwrap();
    assert!(matches!(staged.add_to(&mut lib), Err(Error::NotFound(gone)) if gone == id));
}

#[test]
fn a_folder_no_book_claims_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("lib")).unwrap();
    let stray = lib.root().join("books/1");
    fs::create_dir_all(&stray).unwrap();
    fs::write(stray.join("custom-cover.jpg"), "another book's").unwrap();
    let path = epub(dir.path(), "a.epub", "Dune", "Frank Herbert", None, "a");
    let (book, _) = added(lib.import(&path).unwrap());
    assert_eq!(book.id, BookId::new(1));
    assert!(!stray.join("custom-cover.jpg").exists());
    assert_eq!(fs::read_dir(lib.root().join("removed")).unwrap().count(), 1);
}
