use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use parallax_convert::{Converter, Kepubify};
use parallax_core::device_books::DeviceImport;
use parallax_core::kobo::annotations::sync_annotations;
use parallax_core::kobo::catalog::books_on_device;
use parallax_core::kobo::import::import_from_device;
use parallax_core::kobo::reading::sync_reading;
use parallax_device_kobo::KoboDevice;
use parallax_library::{BookId, Library};
use parallax_types::AnnotationKind;
use rusqlite::Connection;
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

const VERSION: &str =
    "N000000000001,4.1.15,4.38.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388";
const KEPUB: &str = "KEpub/Fantasy/Mini - Test Author.kepub.epub";
const DRM: &str = "KEpub/Locked.epub";
const PDF: &str = "Comics/Strip.pdf";
const STORE: &str = "0a1b2c3d-store-book";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/epub")
        .join(name)
}

fn cid(path: &str) -> String {
    format!("file:///mnt/onboard/{path}")
}

/// `minimal.epub` plus an Adobe `rights.xml`.
fn drm_epub(dest: &Path) {
    let mut src = ZipArchive::new(File::open(fixture("minimal.epub")).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(File::create(dest).unwrap());
    for i in 0..src.len() {
        out.raw_copy_file(src.by_index_raw(i).unwrap()).unwrap();
    }
    out.start_file("META-INF/rights.xml", SimpleFileOptions::default())
        .unwrap();
    out.write_all(b"<rights/>").unwrap();
    out.finish().unwrap();
}

/// ContentID, MimeType, user, title, series, series number, Accessibility.
type Row<'a> = (
    String,
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    BookId,
);

/// A Kobo with a kepubified sideload (series set by calibre), a DRM-protected
/// sideload, a PDF and a store book, as Nickel would list them.
fn fake_kobo(root: &Path) -> KoboDevice {
    let mount = root.join("KOBOeReader");
    fs::create_dir_all(mount.join(".kobo")).unwrap();
    fs::write(mount.join(".kobo/version"), VERSION).unwrap();
    for path in [KEPUB, DRM, PDF] {
        fs::create_dir_all(mount.join(path).parent().unwrap()).unwrap();
    }
    Kepubify::locate()
        .unwrap()
        .convert(&fixture("minimal.epub"), &mount.join(KEPUB))
        .unwrap();
    drm_epub(&mount.join(DRM));
    fs::write(mount.join(PDF), b"%PDF-1.4").unwrap();

    let conn = Connection::open(mount.join(".kobo/KoboReader.sqlite")).unwrap();
    conn.execute_batch(include_str!(
        "../../../tests/fixtures/kobo/schema-db174.sql"
    ))
    .unwrap();
    let insert = "INSERT INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Attribution, Series, SeriesNumber, Accessibility, IsDownloaded)
                  VALUES (?1, 6, ?2, ?3, ?4, 'Test Author', ?5, ?6, ?7, 'true')";
    let rows: [Row; 4] = [
        (
            cid(KEPUB),
            "application/x-kobo-epub+zip",
            "kepub_user",
            "Parallax Test Book",
            Some("Test Saga"),
            Some("3"),
            BookId::new(-1),
        ),
        (
            cid(DRM),
            "application/epub+zip",
            "adobe_user",
            "Locked",
            None,
            None,
            BookId::new(-1),
        ),
        (
            cid(PDF),
            "application/pdf",
            "pdf_user",
            "Strip",
            None,
            None,
            BookId::new(-1),
        ),
        (
            STORE.to_owned(),
            "application/x-kobo-epub+zip",
            "user",
            "Store Book",
            None,
            None,
            BookId::new(1),
        ),
    ];
    for (id, mime, user, title, series, number, access) in rows {
        conn.execute(
            insert,
            rusqlite::params![id, mime, user, title, series, number, access],
        )
        .unwrap();
    }
    drop(conn);
    KoboDevice::open(&mount).unwrap()
}

fn outcome_for<'a>(
    outcomes: &'a [parallax_core::device_books::DeviceImportOutcome],
    id: &str,
) -> &'a DeviceImport {
    outcomes
        .iter()
        .find(|o| o.content_id == id)
        .unwrap()
        .result
        .as_ref()
        .unwrap()
}

fn skipped(o: &DeviceImport) -> &str {
    match o {
        DeviceImport::Skipped { reason } => reason,
        other => panic!("expected a skip, got {other:?}"),
    }
}

#[test]
fn imports_sideloads_cleaned_and_skips_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    let db_before = fs::read(kobo.db_path()).unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();

    let mut progress = Vec::new();
    let outcomes =
        import_from_device(&mut library, &kobo, None, |i, n, _| progress.push((i, n))).unwrap();
    assert_eq!(progress, [(1, 4), (2, 4), (3, 4), (4, 4)]);

    let DeviceImport::Added { book_id } = *outcome_for(&outcomes, &cid(KEPUB)) else {
        panic!("{outcomes:?}");
    };
    assert!(skipped(outcome_for(&outcomes, &cid(DRM))).contains("DRM"));
    assert!(skipped(outcome_for(&outcomes, &cid(PDF))).contains("not an EPUB"));
    assert!(skipped(outcome_for(&outcomes, STORE)).contains("Kobo store"));

    let book = library.book(book_id).unwrap();
    assert_eq!(book.title, "Parallax Test Book");
    assert_eq!(book.original_name, "Mini - Test Author.epub");
    // Nickel's series (written by calibre) is kept since the EPUB has none.
    assert_eq!(book.series.as_deref(), Some("Test Saga"));
    assert_eq!(book.series_index.as_deref(), Some("3"));

    // The stored copy is a plain EPUB.
    let mut zip = ZipArchive::new(File::open(library.book_file(book_id)).unwrap()).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut text = String::new();
        let _ = entry.read_to_string(&mut text);
        assert!(!text.contains("koboSpan"), "{}", entry.name().unwrap());
    }

    // It shows as on the Kobo, up to date, without being sent again.
    let on = books_on_device(&mut library, &kobo).unwrap();
    assert_eq!(on.len(), 1);
    assert_eq!(on[0].content_id, cid(KEPUB));
    assert!(!on[0].stale);

    // Read-only: the device database is untouched and nothing was recorded.
    assert_eq!(fs::read(kobo.db_path()).unwrap(), db_before);
    assert!(!kobo.mount().join(".parallax").exists());

    // A second run finds nothing new.
    let again = import_from_device(
        &mut library,
        &kobo,
        Some(&[cid(KEPUB).into()]),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(
        skipped(outcome_for(&again, &cid(KEPUB))),
        "already in your library"
    );
    assert_eq!(library.books().unwrap().len(), 1);
}

#[test]
fn links_books_the_library_already_has() {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let parallax_library::ImportOutcome::Added { book, .. } =
        library.import(&fixture("minimal.epub")).unwrap()
    else {
        panic!();
    };

    let outcomes = import_from_device(
        &mut library,
        &kobo,
        Some(&[cid(KEPUB).into()]),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(
        *outcome_for(&outcomes, &cid(KEPUB)),
        DeviceImport::Linked { book_id: book.id }
    );
    assert_eq!(library.books().unwrap().len(), 1, "no duplicate");
    assert_eq!(
        books_on_device(&mut library, &kobo).unwrap()[0].book_id,
        book.id
    );
}

/// Parallax's note on the Kobo says which library book it sent, by id. In
/// another library, or after an older version reused it, that's another book,
/// and the next update of it would have replaced this one's file on the Kobo.
#[test]
fn a_book_is_only_linked_by_id_if_it_is_the_same_one() {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    fs::remove_file(kobo.mount().join(KEPUB)).unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let import = |library: &mut Library| match library.import(&fixture("minimal.epub")).unwrap() {
        parallax_library::ImportOutcome::Added { book, .. }
        | parallax_library::ImportOutcome::AlreadyInLibrary { book } => book,
    };
    let noted = |library: &mut Library, title: &str| {
        let book = library.books().unwrap().remove(0);
        let mut edit = book.edit();
        edit.title = title.to_owned();
        library.update(book.id, &edit).unwrap();
        book.id
    };
    let id = import(&mut library).id;
    kobo.send_file_for(&fixture("minimal-v4.kepub.epub"), &KEPUB.into(), Some(id))
        .unwrap();

    // The id is another book's by now: the one on the Kobo is added.
    noted(&mut library, "Third");
    let only = [cid(KEPUB).into()];
    let run = |library: &mut Library| {
        let outcomes = import_from_device(library, &kobo, Some(&only), |_, _, _| {}).unwrap();
        outcome_for(&outcomes, only[0].as_str()).clone()
    };
    let DeviceImport::Added { book_id } = run(&mut library) else {
        panic!("linked to another book");
    };
    assert_ne!(book_id, id);
    assert_eq!(library.book(id).unwrap().title, "Third");
    assert!(
        !library
            .device_copies(&"N000000000001".into())
            .unwrap()
            .iter()
            .any(|copy| copy.book_id == id)
    );

    // The id says which of two books with the same title was sent.
    library.remove(book_id).unwrap();
    noted(&mut library, "parallax test book!");
    assert_eq!(run(&mut library), DeviceImport::Linked { book_id: id });
}

/// EPUBs name authors in many ways, which are tidied as they're read. What you
/// typed in the library isn't.
#[test]
fn a_book_is_known_however_its_authors_were_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    library.import(&fixture("minimal.epub")).unwrap();
    let book = library.books().unwrap().remove(0);
    for (typed, same) in [
        ("A One & B Two", true),
        ("Herbert, Frank", true),
        ("Someone Else", false),
    ] {
        let mut edit = book.edit();
        edit.authors = vec![typed.to_owned()];
        library.update(book.id, &edit).unwrap();
        // As sent, with the edited details.
        let sent = dir.path().join("sent.epub");
        library
            .source(book.id)
            .unwrap()
            .export(&sent, None)
            .unwrap();
        let mut meta = parallax_epub::Epub::open(&sent).unwrap().metadata();
        if !same {
            meta.authors = vec!["Frank Herbert".to_owned()];
        }
        assert_eq!(library.is_same_work(book.id, &meta), same, "{typed}");
    }
}

#[test]
fn reading_progress_reaches_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let outcomes = import_from_device(
        &mut library,
        &kobo,
        Some(&[cid(KEPUB).into()]),
        |_, _, _| {},
    )
    .unwrap();
    let DeviceImport::Added { book_id } = *outcome_for(&outcomes, &cid(KEPUB)) else {
        panic!();
    };
    assert_eq!(library.reading(book_id).unwrap(), None);

    Connection::open(kobo.db_path())
        .unwrap()
        .execute(
            "UPDATE content SET ReadStatus = 1, ___PercentRead = 40, DateLastRead = '2026-10-30T20:00:00Z', TimeSpentReading = 3600 WHERE ContentID = ?1",
            [cid(KEPUB)],
        )
        .unwrap();
    assert_eq!(sync_reading(&mut library, &kobo).unwrap(), 1);
    let r = library.reading(book_id).unwrap().unwrap();
    assert_eq!(
        (
            r.status.as_str(),
            r.percent,
            r.time_spent_secs,
            r.device_serial.as_str()
        ),
        ("reading", 40, Some(3600), "N000000000001")
    );
    assert!(
        r.last_read
            .unwrap()
            .as_str()
            .starts_with("2026-10-30T20:00:00")
    );
    // Nothing changed since: nothing written.
    assert_eq!(sync_reading(&mut library, &kobo).unwrap(), 0);
}

#[test]
fn annotations_are_copied_and_kept_after_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let outcomes = import_from_device(
        &mut library,
        &kobo,
        Some(&[cid(KEPUB).into()]),
        |_, _, _| {},
    )
    .unwrap();
    let DeviceImport::Added { book_id } = *outcome_for(&outcomes, &cid(KEPUB)) else {
        panic!();
    };
    let conn = Connection::open(kobo.db_path()).unwrap();
    for (id, text, note) in [("h1", "A line.", None), ("h2", "Another.", Some("Mine"))] {
        conn.execute(
            "INSERT INTO Bookmark (BookmarkID, VolumeID, ContentID, StartContainerPath, StartContainerChildIndex, StartOffset,
                 EndContainerPath, EndContainerChildIndex, EndOffset, Text, Annotation, ChapterProgress, Hidden, Type)
             VALUES (?1, ?2, ?3, 'p', 0, 0, 'p', 0, 1, ?4, ?5, 0.5, 'false', 'highlight')",
            rusqlite::params![id, cid(KEPUB), format!("/mnt/onboard/{KEPUB}!!c1.xhtml"), text, note],
        )
        .unwrap();
    }
    let annots = kobo.mount().join("Digital Editions/Annotations/KEpub");
    fs::create_dir_all(&annots).unwrap();
    fs::write(annots.join("Plain.epub.annot"), b"<annotationSet/>").unwrap();

    assert_eq!(sync_annotations(&mut library, &kobo).unwrap(), 2);
    assert_eq!(
        sync_annotations(&mut library, &kobo).unwrap(),
        0,
        "nothing new"
    );
    let stored = library.annotations(book_id).unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].kind, AnnotationKind::Note);
    assert_eq!(library.highlight_counts().unwrap()[&book_id], 2);
    assert!(
        dir.path()
            .join("lib/annotation-files/N000000000001/KEpub/Plain.epub.annot")
            .is_file()
    );

    // Deleted on the Kobo: kept in the library, marked as removed there.
    conn.execute("DELETE FROM Bookmark WHERE BookmarkID = 'h1'", [])
        .unwrap();
    assert_eq!(sync_annotations(&mut library, &kobo).unwrap(), 1);
    let stored = library.annotations(book_id).unwrap();
    assert_eq!(stored.len(), 2);
    assert!(!stored.iter().find(|a| a.id == "h1").unwrap().on_device);
}

#[test]
fn kobo_span_highlights_use_the_range_in_the_desktop_epub() {
    check_device_highlight_placement(false);
    check_device_highlight_placement(true);
}

fn check_device_highlight_placement(use_v4_device_copy: bool) {
    let dir = tempfile::tempdir().unwrap();
    let kobo = fake_kobo(dir.path());
    if use_v4_device_copy {
        fs::copy(fixture("minimal-v4.kepub.epub"), kobo.mount().join(KEPUB)).unwrap();
    }
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let outcomes = import_from_device(
        &mut library,
        &kobo,
        Some(&[cid(KEPUB).into()]),
        |_, _, _| {},
    )
    .unwrap();
    let DeviceImport::Added { book_id } = *outcome_for(&outcomes, &cid(KEPUB)) else {
        panic!();
    };

    let conn = Connection::open(kobo.db_path()).unwrap();
    let chapter = format!("/mnt/onboard/{KEPUB}!!c2.xhtml");
    let span = r"span#kobo\.3\.2";
    for (id, quote) in [
        ("mapped", "Kepubify wraps sentences"),
        ("mismatch", "a different passage"),
    ] {
        conn.execute(
            "INSERT INTO Bookmark (BookmarkID, VolumeID, ContentID, StartContainerPath, StartContainerChildIndex, StartOffset,
                 EndContainerPath, EndContainerChildIndex, EndOffset, Text, Annotation, ChapterProgress, Hidden, Type)
             VALUES (?1, ?2, ?3, ?4, -99, 0, ?4, -99, 24, ?5, 'My Kobo note', 0.5, 'false', 'highlight')",
            rusqlite::params![id, cid(KEPUB), chapter, span, quote],
        ).unwrap();
    }

    assert_eq!(sync_annotations(&mut library, &kobo).unwrap(), 2);
    assert_eq!(library.annotations(book_id).unwrap().len(), 2);
    let placements = library.device_reader_highlights(book_id).unwrap();
    assert_eq!(placements.len(), 1);
    let placement = &placements[0];
    assert_eq!(placement.cfi, "epubcfi(/6/4!/4/6,/1:36,/1:60)");
    assert_eq!(placement.href, "c2.xhtml");
    assert_eq!(placement.text, "Kepubify wraps sentences");
    assert_eq!(placement.note.as_deref(), Some("My Kobo note"));
    assert_eq!(sync_annotations(&mut library, &kobo).unwrap(), 0);
    assert_eq!(library.device_reader_highlights(book_id).unwrap().len(), 1);

    // Deleting the highlight on the Kobo keeps the library backup while
    // removing it from the desktop reader page.
    conn.execute("DELETE FROM Bookmark WHERE BookmarkID = 'mapped'", [])
        .unwrap();
    assert_eq!(sync_annotations(&mut library, &kobo).unwrap(), 1);
    assert_eq!(library.annotations(book_id).unwrap().len(), 2);
    assert!(
        library
            .device_reader_highlights(book_id)
            .unwrap()
            .is_empty()
    );
}
