//! `library send` and `library reconcile` do what the app does, following the
//! settings saved in the library.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use parallax_library::{BookId, Library};
use rusqlite::Connection;

struct Setup {
    dir: tempfile::TempDir,
    mount: PathBuf,
}

impl Setup {
    /// A Kobo with an empty collection called Saga, and a library with two
    /// books in that series and a rule that files series.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KOBOeReader");
        fs::create_dir_all(mount.join(".kobo")).unwrap();
        fs::write(
            mount.join(".kobo/version"),
            "N000000000001,4.1.15,4.38.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388",
        )
        .unwrap();
        let setup = Self { dir, mount };
        setup
            .db()
            .execute_batch(include_str!(
                "../../../tests/fixtures/kobo/schema-db174.sql"
            ))
            .unwrap();
        setup.kobo(&["collection", "create", "Saga"]);
        let books = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub");
        for name in ["minimal.epub", "span-renumber.epub"] {
            setup.library(&["add", books.join(name).to_str().unwrap()]);
        }
        for book in setup.books() {
            let (id, title) = (book.to_string(), format!("Book {book}"));
            setup.library(&["edit", &id, "--title", &title, "--series", "Saga"]);
        }
        setup.library(&["rules", "add", "series", "--min", "1"]);
        setup
    }

    fn library_root(&self) -> PathBuf {
        self.dir.path().join("lib")
    }

    fn db(&self) -> Connection {
        Connection::open(self.mount.join(".kobo/KoboReader.sqlite")).unwrap()
    }

    fn books(&self) -> Vec<BookId> {
        let library = Library::open(self.library_root()).unwrap();
        library.books().unwrap().iter().map(|b| b.id).collect()
    }

    /// Runs a `library` command that should fail.
    fn refused(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
            .args(["library", "--library"])
            .arg(self.library_root())
            .args(args)
            .env("PARALLAX_DATA_DIR", self.dir.path().join("data"))
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        out
    }

    fn run(&self, command: &mut Command) -> Output {
        let out = command
            .env("PARALLAX_DATA_DIR", self.dir.path().join("data"))
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{command:?}: {stderr}");
        out
    }

    fn library(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_parallax-cli"));
        command.args(["library", "--library"]);
        self.run(command.arg(self.library_root()).args(args))
    }

    fn kobo(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_parallax-cli"));
        self.run(
            command
                .arg("kobo")
                .args(args)
                .arg("--mount")
                .arg(&self.mount),
        )
    }

    /// Sends a book and returns what was said about it on stderr.
    fn send(&self, book: BookId) -> String {
        let mount = self.mount.to_str().unwrap();
        let id = book.to_string();
        let out = self.library(&["send", &id, "--no-eject", "--mount", mount, "--json"]);
        let sent: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(sent[0]["result"]["Ok"]["device_path"].is_string());
        String::from_utf8(out.stderr).unwrap()
    }

    fn reconcile(&self) -> String {
        let out = self.library(&["reconcile", "--mount", self.mount.to_str().unwrap()]);
        String::from_utf8(out.stdout).unwrap()
    }

    fn collected(&self) -> usize {
        let out = self.kobo(&["collections", "--json"]);
        let collections: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(collections.as_array().unwrap().len(), 1);
        usize::try_from(collections[0]["book_count"].as_u64().unwrap()).unwrap()
    }
}

#[test]
fn send_and_reconcile_follow_the_saved_settings() {
    let setup = Setup::new();
    let books = setup.books();

    setup.library(&["setting", "kobo_rules", "off"]);
    assert!(!setup.send(books[0]).contains("grouping rules"));
    assert_eq!(setup.collected(), 0);
    setup.library(&["setting", "kobo_rules", "--clear"]);
    assert!(
        setup
            .send(books[1])
            .contains("grouping rules added 2 books to collections")
    );
    assert_eq!(setup.collected(), 2);

    // Nickel imports both books.
    let library = Library::open(setup.library_root()).unwrap();
    for copy in library.device_copies(&"N000000000001".into()).unwrap() {
        setup
            .db()
            .execute(
                "INSERT INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Accessibility, IsDownloaded, ReadStatus, ___PercentRead)
                 VALUES (?1, 6, 'application/x-kobo-epub+zip', 'kepub_user', 'Book', -1, 'true', 0, 0)",
                [&copy.content_id],
            )
            .unwrap();
    }
    setup.library(&["setting", "kobo_series", "off"]);
    setup.library(&["setting", "kobo_layout_size", "22"]);
    assert_eq!(
        setup.reconcile(),
        "applied series to 0 books\n\
         grouping rules added 0 books to collections\n\
         put back the place in 0 books sent again\n\
         set the reading layout on 0 books\n\
         updated reading progress for 2 books\n\
         moved the place in 0 books to the Kobo's and 0 to the desktop reader's\n\
         copied 0 new or changed highlights, notes and bookmarks\n"
    );
    setup.library(&["setting", "kobo_series", "--clear"]);
    setup.library(&["setting", "kobo_layout", "on"]);
    let done = setup.reconcile();
    assert!(done.contains("applied series to 2 books"), "{done}");
    assert!(done.contains("set the reading layout on 2 books"), "{done}");
}

#[test]
fn a_genre_rule_groups_by_standard_genre_names() {
    let setup = Setup::new();
    let book = setup.books()[0];
    setup.library(&["edit", &book.to_string(), "--tag", "sci-fi"]);
    setup.library(&["rules", "rm", "1"]);
    setup.library(&["rules", "add", "genre", "--min", "1"]);
    setup.send(book);
    let mount = setup.mount.to_str().unwrap();
    let out = setup.library(&["rules", "preview", "--mount", mount, "--json"]);
    let planned: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(planned[0]["name"], "Science Fiction");
    assert_eq!(planned.as_array().unwrap().len(), 1);

    let error = String::from_utf8(setup.refused(&["rules", "add", "mood"]).stderr).unwrap();
    assert!(
        error.contains("use series, tag, author or genre"),
        "{error}"
    );
}

/// The Kobo keeps Shortlist for itself, so nothing can be filed there.
#[test]
fn a_failure_to_file_books_still_says_what_was_sent() {
    let setup = Setup::new();
    let id = setup.books()[0].to_string();
    let mount = setup.mount.to_str().unwrap();
    let out = setup.refused(&[
        "send",
        &id,
        "--collection",
        "Shortlist",
        "--no-eject",
        "--mount",
        mount,
        "--json",
    ]);
    let sent: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let path = sent[0]["result"]["Ok"]["device_path"].as_str().unwrap();
    assert!(setup.mount.join(path).is_file());
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        error.contains("the books were sent, but filing them into collections failed"),
        "{error}"
    );
    assert!(
        error.contains("Caused by") && error.contains("Shortlist"),
        "{error}"
    );
}

/// The message names its cause, so the cause isn't printed again below it.
#[test]
fn a_kobo_that_cannot_be_read_is_reported_once() {
    let setup = Setup::new();
    fs::write(
        setup.mount.join(".kobo/KoboReader.sqlite"),
        "not a database",
    )
    .unwrap();
    let mount = setup.mount.to_str().unwrap();
    let out = setup.refused(&["genres", "--mount", mount]);
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "Error: Kobo database error: file is not a database\n"
    );
}
