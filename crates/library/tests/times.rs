//! What the library does with the times it saves: each is kept as written, in
//! whatever form, and put in the order it always was.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use parallax_library::{
    Annotation, BookId, HighlightDraft, HighlightFilter, HighlightSort, ImportOutcome, Library,
    NewReading, ReaderPosition, SnapshotOp, select_highlights,
};
use parallax_types::{AnnotationKind, DeviceKind, ReadStatus};
use rusqlite::{Connection, params};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// Forms a saved time can take: Parallax's own, to the second and the
/// millisecond; `to_rfc3339`'s; a hand-edited offset; the Kobo's; and junk.
const FORMS: [&str; 11] = [
    "",
    "2026-11-01T10:00:05Z",
    "2026-11-01T10:00:05.000Z",
    "2026-11-01T10:00:05.123Z",
    "2026-11-01T10:00:05+00:00",
    "2026-11-01T10:00:05.123456789+00:00",
    "2026-11-01T12:00:05+02:00",
    "2026-10-20 20:00:00.000",
    "2026-10-20T20:00:00.000",
    "2026-10-20",
    "yesterday",
];

fn library() -> (tempfile::TempDir, Library, BookId) {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let path = dir.path().join("a.epub");
    write_epub(&path);
    let ImportOutcome::Added { book, .. } = library.import(&path).unwrap() else {
        panic!("not added");
    };
    (dir, library, book.id)
}

fn write_epub(path: &Path) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, body) in [
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        (
            "content.opf",
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Dune</dc:title><dc:identifier id="u">urn:x:a</dc:identifier></metadata><manifest/><spine/></package>"#,
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn database(dir: &tempfile::TempDir) -> Connection {
    Connection::open(dir.path().join("lib/library.sqlite")).unwrap()
}

fn place() -> ReaderPosition {
    ReaderPosition {
        href: "c1.xhtml".into(),
        cfi: "c".into(),
        fraction: 0.5,
        quote: None,
    }
}

fn reading(serial: &str, last_read: Option<&str>) -> NewReading {
    NewReading {
        device_serial: serial.into(),
        status: ReadStatus::Reading,
        percent: 10,
        last_read: last_read.map(Into::into),
        time_spent_secs: None,
        chapter: None,
    }
}

fn annotation(id: &str, text: &str, created: Option<&str>, modified: Option<&str>) -> Annotation {
    Annotation {
        id: id.into(),
        device_serial: "KOBO".into(),
        source: DeviceKind::Kobo,
        kind: AnnotationKind::Highlight,
        text: Some(text.into()),
        note: None,
        chapter: None,
        position: 1.0,
        created: created.map(Into::into),
        modified: modified.map(Into::into),
        on_device: true,
        reader_location: None,
    }
}

fn json(value: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn every_form_of_time_is_read_and_saved_as_written() {
    for form in FORMS {
        let (dir, mut library, id) = library();
        library
            .record_device_copy(id, &"KOBO".into(), &"a".into(), &"a".into())
            .unwrap();
        library
            .record_reading(id, &reading("KOBO", Some(form)))
            .unwrap();
        library.save_reading_stats(&"KOBO".into(), "{}").unwrap();
        library.set_reader_position(id, &place()).unwrap();
        library
            .sync_annotations(
                id,
                &"KOBO".into(),
                &[annotation("a", "x", Some(form), Some(form))],
            )
            .unwrap();
        let draft = HighlightDraft {
            cfi: "c".into(),
            href: "c1.xhtml".into(),
            fraction: 0.5,
            text: "y".into(),
            note: None,
            color: parallax_library::HighlightColor::Blue,
        };
        library.save_reader_highlight(id, None, &draft).unwrap();
        let db = database(&dir);
        for sql in [
            "UPDATE books SET added_at = ?1, modified_at = ?1",
            "UPDATE device_copies SET sent_at = ?1",
            "UPDATE reading SET seen_at = ?1",
            "UPDATE reading_stats SET taken_at = ?1",
            "UPDATE reader_highlights SET created_at = ?1, updated_at = ?1",
        ] {
            assert_eq!(db.execute(sql, params![form]).unwrap(), 1, "{sql}");
        }

        let book = json(&library.book(id).unwrap());
        assert_eq!(
            (&book["added_at"], &book["modified_at"]),
            (&form.into(), &form.into())
        );
        let listed = library.listed(library.books().unwrap()).unwrap();
        assert_eq!(json(&listed[0].book)["added_at"], form);
        assert_eq!(json(&listed[0].book)["modified_at"], form);
        let progress = json(&listed[0].reading);
        assert_eq!(progress["last_read"], form);
        assert_eq!(progress["seen_at"], form);
        let summaries = json(&library.list_summaries().unwrap());
        assert_eq!(summaries[0]["added_at"], form);
        assert_eq!(summaries[0]["reading"]["last_read"], form);
        let copies = library.device_copies(&"KOBO".into()).unwrap();
        assert_eq!(json(&copies[0].sent_at), form);
        let (_, taken_at, _) = library.latest_reading_stats().unwrap().unwrap();
        assert_eq!(json(&taken_at), form);
        let made = json(&library.reader_highlights(id).unwrap());
        assert_eq!(
            (&made[0]["created_at"], &made[0]["updated_at"]),
            (&form.into(), &form.into())
        );
        let copied = json(&library.annotations(id).unwrap());
        assert_eq!(
            (&copied[0]["created"], &copied[0]["modified"]),
            (&form.into(), &form.into())
        );
        assert_eq!(library.highlights().unwrap().len(), 2, "{form:?}");

        // A time handed back to be saved is saved as it was.
        library
            .set_reader_position_at(id, &place(), &form.into())
            .unwrap();
        let saved_at = library.reader_position_saved_at(id).unwrap().unwrap();
        assert_eq!(json(&saved_at), form);

        // Going back to a snapshot keeps each one and doesn't mind any.
        library.snapshot(SnapshotOp::Tidy, None).unwrap();
        let file = library.snapshots()[0].file.clone();
        library.restore_snapshot(&file).unwrap();
        assert_eq!(json(&library.book(id).unwrap())["modified_at"], form);
    }
}

#[test]
fn the_latest_read_comes_first_as_the_times_are_written() {
    // Each beats the one before it, as text: junk sorts by its letters, and a
    // whole second after the fractions of that second.
    let ascending = [
        None,
        Some(""),
        Some("2026-11-01 10:00:09"),
        Some("2026-11-01T10:00:05+00:00"),
        Some("2026-11-01T10:00:05.123Z"),
        Some("2026-11-01T10:00:05Z"),
        Some("yesterday"),
    ];
    for pair in ascending.windows(2) {
        let (_dir, library, id) = library();
        library.record_reading(id, &reading("b", pair[1])).unwrap();
        library.record_reading(id, &reading("a", pair[0])).unwrap();
        let picked = library.reading(id).unwrap().unwrap();
        // No time and an empty one tie, and the later report wins.
        if pair[0].unwrap_or_default() != pair[1].unwrap_or_default() {
            assert_eq!(picked.device_serial, "b", "{pair:?}");
            assert_eq!(
                library.listed(library.books().unwrap()).unwrap()[0]
                    .reading
                    .as_ref()
                    .unwrap()
                    .device_serial,
                "b"
            );
        }
    }
}

#[test]
fn highlights_are_newest_first_with_the_kobos_form_read_as_the_others() {
    let (_dir, mut library, id) = library();
    let dated = [
        ("junk", Some("yesterday"), None),
        ("later", Some("2026-11-01T10:00:06Z"), None),
        ("second", Some("2026-11-01T10:00:05Z"), None),
        ("spaced", Some("2026-11-01 10:00:05.500"), None),
        ("millis", Some("2026-11-01T10:00:05.123Z"), None),
        ("offset", Some("2026-11-01T10:00:05+00:00"), None),
        ("changed", None, Some("2026-10-01T00:00:00Z")),
        ("empty", Some(""), None),
        ("undated", None, None),
    ];
    let items: Vec<_> = dated
        .iter()
        .map(|(id, created, modified)| annotation(id, id, *created, *modified))
        .collect();
    library
        .sync_annotations(id, &"KOBO".into(), &items)
        .unwrap();
    let books = library.books().unwrap();
    let newest: Vec<_> = select_highlights(
        &books,
        library.highlights().unwrap(),
        &HighlightFilter::default(),
        HighlightSort::Newest,
    )
    .into_iter()
    .map(|h| h.text.unwrap())
    .collect();
    assert_eq!(
        newest,
        [
            "junk", "later", "second", "spaced", "millis", "offset", "changed", "empty", "undated"
        ]
    );
}

#[test]
fn a_passage_saved_twice_keeps_the_first_made_and_the_last_changed() {
    let cases = [
        // (one, other, first, last)
        ("2026-11-01 10:00:06.000", "2026-11-01T10:00:05Z", 1, 0),
        ("2026-11-01T10:00:05.000", "2026-11-01T10:00:05Z", 0, 1),
        (
            "2026-11-01T10:00:05+00:00",
            "2026-11-01T10:00:05.123Z",
            0,
            1,
        ),
        ("", "2026-11-01T10:00:05Z", 0, 1),
        ("yesterday", "2026-11-01T10:00:05Z", 1, 0),
    ];
    for (one, other, first, last) in cases {
        let (_dir, mut library, id) = library();
        // The same passage at the same place on two Kobos.
        let passage = "I must not fear. Fear is the mind-killer. Fear is the little-death that brings \
             total obliteration. I will face my fear and I will permit it to pass over me.";
        for (serial, date) in [("KOBO", one), ("KOBO2", other)] {
            let mut item = annotation(serial, passage, Some(date), Some(date));
            item.device_serial = serial.into();
            library
                .sync_annotations(id, &serial.into(), &[item])
                .unwrap();
        }
        let [merged] = library.highlights().unwrap().try_into().unwrap();
        let merged = json(&merged);
        assert_eq!(merged["created"], [one, other][first], "{one:?} {other:?}");
        assert_eq!(merged["modified"], [one, other][last], "{one:?} {other:?}");
    }
}

#[test]
fn a_copy_of_a_changed_book_is_dated_before_the_change() {
    // What `modified_at` says after the book was read for sending, and the
    // `sent_at` the copy then gets; `None` for when it was read.
    let cases = [
        ("2000-01-01T00:00:00.500Z", Some("2000-01-01T00:00:00.499Z")),
        ("2000-01-01T00:00:00Z", Some("1999-12-31T23:59:59.999Z")),
        (
            "2000-01-01T02:00:00+02:00",
            Some("1999-12-31T23:59:59.999Z"),
        ),
        ("9999-01-01T00:00:00.000Z", None),
        ("yesterday", None),
    ];
    for (changed, sent) in cases {
        let (dir, library, id) = library();
        let source = library.source(id).unwrap();
        database(&dir)
            .execute("UPDATE books SET modified_at = ?1", [changed])
            .unwrap();
        assert!(
            library
                .record_sent(
                    &source.version(),
                    &"KOBO".into(),
                    &"a".into(),
                    &"a".into(),
                    None
                )
                .unwrap()
        );
        let copies = library.device_copies(&"KOBO".into()).unwrap();
        let got = json(&copies[0].sent_at);
        let got = got.as_str().unwrap();
        match sent {
            Some(sent) => assert_eq!(got, sent, "{changed:?}"),
            None => assert!(got != changed && got.ends_with('Z'), "{changed:?} {got}"),
        }
    }
    // Text before the read that isn't a time leaves the copy dated as the book
    // was when it was read.
    let (dir, library, id) = library();
    let source = library.source(id).unwrap();
    database(&dir)
        .execute("UPDATE books SET modified_at = '1 day ago'", [])
        .unwrap();
    library
        .record_sent(
            &source.version(),
            &"KOBO".into(),
            &"a".into(),
            &"a".into(),
            None,
        )
        .unwrap();
    let copies = library.device_copies(&"KOBO".into()).unwrap();
    assert_eq!(json(&copies[0].sent_at), json(&source.book.modified_at));
}

#[test]
fn a_snapshots_note_is_written_as_before() {
    let (_dir, library, _) = library();
    let path = library.snapshot(SnapshotOp::Remove, Some("Dune")).unwrap();
    let note = std::fs::read_to_string(path.with_extension("json")).unwrap();
    let at = library.snapshots()[0].at.clone();
    let at = json(&at);
    assert_eq!(
        note,
        format!(
            "{{\n  \"file\": \"\",\n  \"at\": {at},\n  \"op\": \"remove\",\n  \"detail\": \"Dune\",\n  \"books\": 1\n}}"
        )
    );
}
