//! Contributor roles and catalogue links as the library saves them and writes
//! them into comics.

use std::fs::File;
use std::io::{Cursor, Write};

use parallax_comic::Cbz;
use parallax_library::{Book, ImportOutcome, Library};
use serde_json::json;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn comic(library: &mut Library, dir: &std::path::Path, info: &str) -> Book {
    let path = dir.join("Example v1.cbz");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.start_file("1.png", SimpleFileOptions::default())
        .unwrap();
    let mut png = Cursor::new(Vec::new());
    image::GrayImage::from_pixel(4, 4, image::Luma([0]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    zip.write_all(png.get_ref()).unwrap();
    zip.start_file("ComicInfo.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(info.as_bytes()).unwrap();
    zip.finish().unwrap();
    match library.import(&path).unwrap() {
        ImportOutcome::Added { book, .. } => book,
        ImportOutcome::AlreadyInLibrary { .. } => panic!("expected a new comic"),
    }
}

fn database(library: &Library) -> rusqlite::Connection {
    rusqlite::Connection::open(library.root().join("library.sqlite")).unwrap()
}

fn column(library: &Library, book: &Book, column: &str) -> String {
    database(library)
        .query_row(
            &format!("SELECT {column} FROM books WHERE id = ?1"),
            [book.id],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn edited_roles_are_saved_trimmed_and_lowercased() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = comic(&mut library, dir.path(), "<ComicInfo/>");
    let mut edit = serde_json::to_value(book.edit()).unwrap();
    edit["contributors"] = json!([
        {"name": " A ", "role": " TRL "},
        {"name": "B", "role": "   "},
        {"name": "C", "role": "Free Text"},
        {"name": "D", "role": "aut"},
        {"name": "  ", "role": "ill"},
    ]);
    library
        .update(book.id, &serde_json::from_value(edit).unwrap())
        .unwrap();
    assert_eq!(
        column(&library, &book, "contributors"),
        r#"[{"name":"A","role":"trl"},{"name":"B","role":"ctb"},{"name":"C","role":"free text"},{"name":"D","role":"aut"}]"#
    );
}

#[test]
fn roles_saved_by_anyone_are_read_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = comic(&mut library, dir.path(), "<ComicInfo/>");
    let saved = r#"[{"name":"A","role":"TRL"},{"name":"B","role":" edt "},{"name":"C","role":""},{"name":"D","role":"later"}]"#;
    database(&library)
        .execute(
            "UPDATE books SET contributors = ?1 WHERE id = ?2",
            rusqlite::params![saved, book.id],
        )
        .unwrap();
    let read = library.book(book.id).unwrap();
    assert_eq!(serde_json::to_string(&read.contributors).unwrap(), saved);
    let listed = library.books().unwrap().remove(0);
    assert_eq!(serde_json::to_string(&listed.contributors).unwrap(), saved);
}

#[test]
fn comic_credits_take_their_roles_and_give_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = comic(
        &mut library,
        dir.path(),
        "<ComicInfo><Writer>W</Writer><Penciller>P</Penciller><Inker>I</Inker>\
         <Colorist>C</Colorist><Letterer>L</Letterer><CoverArtist>V</CoverArtist>\
         <Editor>E</Editor><Translator>T</Translator></ComicInfo>",
    );
    assert_eq!(
        column(&library, &book, "contributors"),
        r#"[{"name":"P","role":"art"},{"name":"I","role":"art"},{"name":"C","role":"clr"},{"name":"L","role":"ctb"},{"name":"V","role":"cov"},{"name":"E","role":"edt"},{"name":"T","role":"trl"}]"#
    );

    // Saved by hand in a case an edit wouldn't leave: not that role.
    database(&library)
        .execute(
            "UPDATE books SET contributors = ?1 WHERE id = ?2",
            rusqlite::params![
                r#"[{"name":"A","role":"art"},{"name":"B","role":"ill"},{"name":"X","role":"ART"},{"name":"C","role":"clr"},{"name":"V","role":"cov"},{"name":"E","role":"edt"},{"name":"T","role":"trl"},{"name":"Other","role":"nrt"}]"#,
                book.id
            ],
        )
        .unwrap();
    let out = dir.path().join("out.cbz");
    library.export(book.id, &out).unwrap();
    let info = Cbz::open(&out).unwrap().comic_info().unwrap().clone();
    assert_eq!(info.get("Writer"), Some("W"));
    assert_eq!(info.get("Penciller"), Some("A, B"));
    assert_eq!(info.get("Colorist"), Some("C"));
    assert_eq!(info.get("CoverArtist"), Some("V"));
    assert_eq!(info.get("Editor"), Some("E"));
    assert_eq!(info.get("Translator"), Some("T"));
    // The new list has no I or L, so they leave the fields export never adds to.
    assert_eq!(info.get("Inker"), None);
    assert_eq!(info.get("Letterer"), None);
}

#[test]
fn the_first_catalogue_link_is_a_comics_web_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = comic(&mut library, dir.path(), "<ComicInfo/>");
    for (identifiers, web) in [
        (json!([{"scheme": "metron", "value": "1"}]), None),
        (json!([{"scheme": "METRON-URL", "value": "no"}]), None),
        (
            json!([{"scheme": "isbn", "value": "1"},
                   {"scheme": "mangainfo-url", "value": "first"},
                   {"scheme": "metron-url", "value": "second"}]),
            Some("first"),
        ),
        (
            json!([{"scheme": "metron-url", "value": "anything"}]),
            Some("anything"),
        ),
    ] {
        database(&library)
            .execute(
                "UPDATE books SET identifiers = ?1 WHERE id = ?2",
                rusqlite::params![identifiers.to_string(), book.id],
            )
            .unwrap();
        let out = dir.path().join("out.cbz");
        library.export(book.id, &out).unwrap();
        let info = Cbz::open(&out).unwrap().comic_info().unwrap().clone();
        assert_eq!(info.get("Web"), web, "{identifiers}");
    }
}
