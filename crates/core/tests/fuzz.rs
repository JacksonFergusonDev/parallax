//! Mutated book bundles and imports from other apps must give errors or less
//! data, never a panic, a hang, runaway memory or a file outside its folder.
//! See `engineering/fuzzing.md`.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use parallax_convert::amazon::InProcess;
use parallax_core::{calibre, export, goodreads, ingest};
use parallax_library::Library;
use parallax_testkit::{
    Entry, Limits, Rng, build_zip, fixture, fuzz_targets, mutate_bytes, mutate_text, mutate_zip,
    run,
};
use rusqlite::Connection;

const MANIFEST: &[u8] = br#"{"parallax":1,"books":[{"file":"minimal.epub","identifiers":[["isbn","9780000000000"]],"publisher":"P","description":"D","language":"en","kind":"book","direction":"ltr"}]}"#;

fn entries() -> Vec<Entry> {
    vec![
        Entry::new("parallax.json", MANIFEST),
        Entry::new("minimal.epub", fixture("epub/minimal.epub")),
        Entry::new("sub/book.mobi", fixture("amazon/old.mobi")),
    ]
}

/// Imports `input` as an archive, and checks that nothing appeared beside it.
fn importing(
    limits: Limits,
    name: &str,
    seed: Vec<u8>,
    mutate_seed: impl FnMut(&mut Rng) -> Vec<u8>,
) {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let root = dir.path().to_path_buf();
    let library = Library::open(root.join("library")).expect("a new library");
    let library = Arc::new(Mutex::new(library));
    run(name, limits, &[seed], mutate_seed, move |input| {
        let archive = root.join("bundle.zip");
        fs::write(&archive, input).expect("writing the input");
        let mut library = library
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ingest::import_archive(&mut *library, &InProcess, &archive, |_| {});
        let mut names: Vec<_> = fs::read_dir(&root)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["bundle.zip", "library"], "a file escaped");
    });
}

fn zip_bundle(limits: Limits) {
    let entries = entries();
    let seed = build_zip(&entries);
    importing(limits, "zip-bundle", seed, move |rng| {
        mutate_zip(rng, &entries)
    });
}

fn seven_zip_bundle(limits: Limits) {
    let seed = fixture("book-archives/books.7z");
    importing(limits, "7z-bundle", seed.clone(), move |rng| {
        mutate_bytes(rng, &seed, &[])
    });
}

fn manifest(limits: Limits) {
    let seed = MANIFEST.to_vec();
    let text = String::from_utf8(seed.clone()).expect("UTF-8");
    let dir = tempfile::tempdir().expect("a temporary folder");
    run(
        "manifest",
        limits,
        std::slice::from_ref(&seed),
        |rng| mutate_text(rng, &text).into_bytes(),
        move |input| {
            let path = dir.path().join("export.zip");
            let zip = build_zip(&[Entry::new("parallax.json", input)]);
            fs::write(&path, zip).expect("writing the input");
            let _ = export::read_manifest(&path);
        },
    );
}

fn goodreads_csv(limits: Limits) {
    let seed = fixture("goodreads/library-export.csv");
    let text = String::from_utf8(seed.clone()).expect("UTF-8");
    run(
        "goodreads",
        limits,
        std::slice::from_ref(&seed),
        |rng| mutate_text(rng, &text).into_bytes(),
        |input| {
            let _ = goodreads::parse(input);
        },
    );
}

/// A calibre database with one book in it.
fn metadata_db() -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = dir.path().join("metadata.db");
    let conn = Connection::open(&path).expect("a new database");
    conn.execute_batch(include_str!("../../../tests/fixtures/calibre/schema.sql"))
        .expect("the schema");
    conn.execute_batch(
        "INSERT INTO books (id, title, sort, path, has_cover) VALUES (1, 'T', 'T', 'A/T (1)', 1);
         INSERT INTO authors (id, name) VALUES (1, 'A');
         INSERT INTO books_authors_link (book, author) VALUES (1, 1);
         INSERT INTO data (book, format, uncompressed_size, name) VALUES (1, 'EPUB', 1, 'T - A');
         INSERT INTO comments (book, text) VALUES (1, '<p>About it.</p>');
         INSERT INTO identifiers (book, type, val) VALUES (1, 'isbn', '9780000000000');",
    )
    .expect("the book");
    drop(conn);
    fs::read(path).expect("reading it back")
}

/// A calibre database with a hostile recursive view disguised as a table.
fn hostile_view_db() -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = dir.path().join("metadata.db");
    let conn = Connection::open(&path).expect("a new database");
    conn.execute_batch(include_str!("../../../tests/fixtures/calibre/schema.sql"))
        .expect("the schema");
    conn.execute_batch(
        "DROP TABLE comments;
         CREATE VIEW comments AS
         WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c)
         SELECT n AS id, n AS book, 'x' AS text FROM c;",
    )
    .expect("hostile view");
    drop(conn);
    fs::read(path).expect("reading it back")
}

fn calibre_db(limits: Limits) {
    let seeds = vec![metadata_db(), hostile_view_db()];
    let dir = tempfile::tempdir().expect("a temporary folder");
    run(
        "calibre",
        limits,
        &seeds,
        |rng| {
            let seed = rng.pick(&seeds).clone();
            mutate_bytes(rng, &seed, &seeds)
        },
        move |input| {
            fs::write(dir.path().join("metadata.db"), input).expect("writing the input");
            if let Ok(books) = calibre::read_library(dir.path()) {
                for (_, file) in books.iter().flat_map(|book| &book.formats) {
                    assert!(file.starts_with(dir.path()) && !has_parent(file), "outside");
                }
            }
        },
    );
}

fn has_parent(path: &Path) -> bool {
    path.components()
        .any(|part| part == std::path::Component::ParentDir)
}

fuzz_targets! {
    zip_bundles: 150 => zip_bundle;
    seven_zip_bundles: 150 => seven_zip_bundle;
    export_manifests: 300 => manifest;
    goodreads_exports: 300 => goodreads_csv;
    calibre_databases: 500 => calibre_db;
}
