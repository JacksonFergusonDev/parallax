//! Where metadata came from, as it's saved and as catalogues are matched.

use std::path::Path;

use parallax_core::enhance::{self, Accepted, DeviceClues, Proposal};
use parallax_core::settings::METRON_TOKEN;
use parallax_library::{Book, ImportOutcome, Library};
use parallax_metadata::{Fetch, FetchError};
use serde_json::json;

fn novel(library: &mut Library) -> Book {
    let epub = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
    let ImportOutcome::Added { book, .. } = library.import(&epub).unwrap() else {
        panic!("expected a book");
    };
    book
}

fn database(library: &Library) -> rusqlite::Connection {
    rusqlite::Connection::open(library.root().join("library.sqlite")).unwrap()
}

fn origins(library: &Library, book: &Book) -> String {
    database(library)
        .query_row(
            "SELECT metadata_origins FROM books WHERE id = ?1",
            [book.id],
            |r| r.get(0),
        )
        .unwrap()
}

/// Names another version or a person wrote are kept, shown and sorted with
/// the others, and never stop a book being read or restored.
#[test]
fn unknown_source_names_are_kept_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = novel(&mut library);
    let saved = r#"{"tags":{"kind":"lookup","sources":["Zine","Apple Books","Apple Books"]},"publisher":{"kind":"lookup","sources":["zine","wikidata",""," Metron"]}}"#;
    database(&library)
        .execute(
            "UPDATE books SET metadata_origins = ?1 WHERE id = ?2",
            rusqlite::params![saved, book.id],
        )
        .unwrap();
    let read = library.book(book.id).unwrap();
    assert_eq!(
        serde_json::to_string(&read.metadata_origins).unwrap(),
        saved
    );
    let listed = library.books().unwrap().remove(0);
    assert_eq!(
        serde_json::to_string(&listed.metadata_origins).unwrap(),
        saved
    );

    let accepted: Accepted = serde_json::from_value(json!({
        "book_id": book.id,
        "series": ["Saga", "1"],
        "series_source": "Somewhere Else",
        "genres": ["Fantasy"],
        "genre_sources": {"Fantasy": ["Wikidata", "open library", "Apple Books"]},
    }))
    .unwrap();
    enhance::apply(&mut library, &[accepted]).unwrap();
    assert_eq!(
        origins(&library, &book),
        r#"{"series":{"kind":"lookup","sources":["Somewhere Else"]},"series_index":{"kind":"lookup","sources":["Somewhere Else"]},"tags":{"kind":"lookup","sources":["Apple Books","Wikidata","Zine","open library"]},"publisher":{"kind":"lookup","sources":["zine","wikidata",""," Metron"]}}"#
    );

    let snapshot = library.snapshots().remove(0);
    let before = origins(&library, &book);
    database(&library)
        .execute("UPDATE books SET metadata_origins = '{}'", [])
        .unwrap();
    library.restore_snapshot(&snapshot.file).unwrap();
    assert_eq!(origins(&library, &book), saved);
    assert_ne!(before, saved);
}

/// Mangainfo's answers for one manga volume.
struct Mangainfo;

impl Fetch for Mangainfo {
    fn get(&self, url: &str, _: &[(&str, &str)]) -> Result<String, FetchError> {
        Ok(if url.ends_with("/series/berserk") {
            r#"{"data":{"title":"Berserk","url":"https://mangainfo.com/series/berserk","genres":["Fantasy"],"creators":[{"name":"Kentaro Miura","role":"story_and_art"}],"description":"A fictional synopsis for this fixture."}}"#
        } else if url.contains("/series/berserk/volumes") {
            r#"{"data":[{"number":1}]}"#
        } else {
            r#"{"data":[{"slug":"berserk","title":"Berserk"}]}"#
        }
        .into())
    }
}

struct Broken;

impl Fetch for Broken {
    fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<String, FetchError> {
        Err(FetchError::Http("down".into()))
    }

    fn get_authenticated(
        &self,
        _: &str,
        _: &[(&str, &str)],
        _: &str,
    ) -> Result<String, FetchError> {
        Err(FetchError::Http("down".into()))
    }
}

fn comic(library: &mut Library, dir: &Path, info: &str) -> Book {
    use std::io::Write;
    let path = dir.join("Berserk v01.cbz");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("1.png", options).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::GrayImage::from_pixel(4, 4, image::Luma([0]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    zip.write_all(png.get_ref()).unwrap();
    zip.start_file("ComicInfo.xml", options).unwrap();
    zip.write_all(info.as_bytes()).unwrap();
    zip.finish().unwrap();
    let ImportOutcome::Added { book, .. } = library.import(&path).unwrap() else {
        panic!("expected a comic");
    };
    book
}

fn propose(library: &Library, book: &Book, fetch: &dyn Fetch) -> Proposal {
    let books = [book.clone()];
    enhance::propose(
        &books,
        &enhance::options(library, &books),
        fetch,
        &DeviceClues::default(),
        |_, _, _| {},
    )
    .remove(0)
}

#[test]
fn a_manga_catalogue_is_credited_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    let book = comic(
        &mut library,
        dir.path(),
        "<ComicInfo><Series>Berserk</Series><Manga>YesAndRightToLeft</Manga></ComicInfo>",
    );
    let mut proposal = propose(&library, &book, &Mangainfo);
    let json = serde_json::to_value(&proposal).unwrap();
    assert!(
        json["authors"]["sources"]
            .as_array()
            .unwrap()
            .contains(&json!("Mangainfo"))
    );
    assert_eq!(json["genres"][0]["sources"], json!(["Mangainfo"]));
    assert_eq!(json["details"]["source"], "Mangainfo");
    assert_eq!(json["record"]["catalog"], "mangainfo");

    // The record goes with whatever was taken from the catalogue.
    assert!(proposal.confident().record.is_some());
    proposal.authors = None;
    proposal.series = None;
    proposal.details = None;
    assert!(proposal.confident().record.is_some(), "a genre");
    proposal.genres.clear();
    assert!(proposal.confident().record.is_none(), "nothing");
}

#[test]
fn a_failed_catalogue_is_named_in_the_problem() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("lib")).unwrap();
    library.set_setting(METRON_TOKEN.key, Some("test")).unwrap();
    let manga = comic(
        &mut library,
        dir.path(),
        "<ComicInfo><Series>Berserk</Series><Number>1</Number><Manga>YesAndRightToLeft</Manga></ComicInfo>",
    );
    let problems = propose(&library, &manga, &Broken).problems;
    assert!(
        problems.iter().any(|p| p.starts_with("Mangainfo: ")),
        "{problems:?}"
    );

    let comic = library
        .set_comic_kind(
            manga.id,
            parallax_library::Kind::Comic,
            parallax_library::Direction::Ltr,
        )
        .unwrap();
    let problems = propose(&library, &comic, &Broken).problems;
    assert!(
        problems.iter().any(|p| p.starts_with("Metron: ")),
        "{problems:?}"
    );
}
