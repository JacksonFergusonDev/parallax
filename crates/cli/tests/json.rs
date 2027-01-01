//! With `--json`, stdout holds the JSON payload and nothing else.
//!
//! Everything runs on a temporary library and the fixture Kobo. Commands that
//! would eject are given `--no-eject`, and every device command a `--mount`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use parallax_library::Library;
use rusqlite::Connection;
use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

struct Setup {
    dir: tempfile::TempDir,
}

impl Setup {
    /// A Kobo with an empty database and a library that doesn't exist yet.
    fn new() -> Self {
        let setup = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(setup.mount().join(".kobo")).unwrap();
        fs::write(
            setup.mount().join(".kobo/version"),
            "N000000000001,4.1.15,4.38.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388",
        )
        .unwrap();
        setup
            .db()
            .execute_batch(include_str!(
                "../../../tests/fixtures/kobo/schema-db174.sql"
            ))
            .unwrap();
        setup
    }

    fn mount(&self) -> PathBuf {
        self.dir.path().join("KOBOeReader")
    }

    fn library_root(&self) -> PathBuf {
        self.dir.path().join("lib")
    }

    fn db(&self) -> Connection {
        Connection::open(self.mount().join(".kobo/KoboReader.sqlite")).unwrap()
    }

    fn output(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
            .args(args)
            .arg("--json")
            .env("PARALLAX_DATA_DIR", self.dir.path().join("data"))
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR")
            .output()
            .unwrap()
    }

    /// The payload of a command that should work.
    fn json(&self, args: &[&str]) -> Value {
        let out = self.output(args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "{args:?}: {e} in {:?}",
                String::from_utf8_lossy(&out.stdout)
            )
        })
    }

    fn library(&self, args: &[&str]) -> Value {
        let root = self.library_root();
        let mut all = vec!["library", "--library", root.to_str().unwrap()];
        all.extend(args);
        self.json(&all)
    }

    /// A `library` command that reads or writes the Kobo.
    fn library_on_kobo(&self, args: &[&str]) -> Value {
        let mount = self.mount();
        let mut all = args.to_vec();
        all.extend(["--mount", mount.to_str().unwrap()]);
        self.library(&all)
    }

    fn kobo(&self, args: &[&str]) -> Value {
        let mount = self.mount();
        let mut all = vec!["kobo"];
        all.extend(args);
        all.extend(["--mount", mount.to_str().unwrap()]);
        self.json(&all)
    }

    /// Adds a fixture EPUB and returns its id.
    fn add(&self, name: &str) -> String {
        let added = self.library(&["add", fixture("epub").join(name).to_str().unwrap()]);
        added[0]["result"]["Ok"]["book"]["id"].to_string()
    }

    /// Sends a book to the Kobo, has it imported as Nickel would, and returns
    /// where it is.
    fn send(&self, id: &str) -> String {
        let sent = self.library_on_kobo(&["send", id, "--no-eject"]);
        let path = sent[0]["result"]["Ok"]["device_path"].as_str().unwrap();
        let library = Library::open(self.library_root()).unwrap();
        let copies = library.device_copies(&"N000000000001".into()).unwrap();
        let copy = copies.iter().find(|c| c.device_path == path).unwrap();
        self.db()
            .execute(
                "INSERT INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Accessibility, IsDownloaded, ReadStatus, ___PercentRead)
                 VALUES (?1, 6, 'application/x-kobo-epub+zip', 'kepub_user', 'Book', -1, 'true', 0, 0)",
                [&copy.content_id],
            )
            .unwrap();
        path.to_owned()
    }
}

#[test]
fn adding_editing_removing_and_restoring_books() {
    let setup = Setup::new();
    let book = fixture("epub/minimal.epub");
    let missing = setup.dir.path().join("missing.epub");
    let added = setup.library(&["add", book.to_str().unwrap(), missing.to_str().unwrap()]);
    assert_eq!(added[0]["result"]["Ok"]["kind"], "added");
    assert_eq!(added[1]["file"], missing.to_str().unwrap());
    assert!(added[1]["result"]["Err"].is_string());
    let id = added[0]["result"]["Ok"]["book"]["id"].to_string();
    let again = setup.library(&["add", book.to_str().unwrap()]);
    assert_eq!(again[0]["result"]["Ok"]["kind"], "already_in_library");

    let edited = setup.library(&["edit", &id, "--title", "New title"]);
    assert_eq!(edited["title"], "New title");
    assert_eq!(setup.library(&["ls"])[0]["title"], "New title");

    let exported = setup.dir.path().join("out.epub");
    let out = setup.library(&["export", &id, exported.to_str().unwrap()]);
    assert_eq!(out["path"], exported.to_str().unwrap());
    assert_eq!(out["book"]["title"], "New title");

    let image = setup.dir.path().join("cover.png");
    // A 1×1 PNG.
    fs::write(
        &image,
        [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d,
            0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();
    let covered = setup.library(&["cover", &id, "--file", image.to_str().unwrap()]);
    assert_eq!(covered["id"].to_string(), id);
    assert_eq!(
        setup.library(&["cover", &id, "--reset"])["title"],
        "New title"
    );

    assert_eq!(setup.library(&["rm", &id])["title"], "New title");
    assert_eq!(setup.library(&["ls"]), json!([]));
    let snapshots = setup.library(&["snapshots"]);
    assert_eq!(snapshots[0]["op"], "remove");
    let restored = setup.library(&["restore", snapshots[0]["file"].as_str().unwrap()]);
    assert_eq!(restored["restored"], 1);
    assert!(restored["safety_snapshot"].is_string());
}

#[test]
fn annotations_print_json_and_keep_the_format_of_a_file() {
    let setup = Setup::new();
    let id = setup.add("minimal.epub");
    assert!(setup.library(&["annotations", &id]).is_object());
    assert!(
        setup
            .library(&["annotations", &id, "--format", "json"])
            .is_object()
    );

    let file = setup.dir.path().join("notes.md");
    let saved = setup.library(&["annotations", &id, "--out", file.to_str().unwrap()]);
    assert_eq!(saved["annotations"], 0);
    assert!(fs::read_to_string(&file).unwrap().starts_with('#'));

    let root = setup.library_root();
    let refused = setup.output(&[
        "library",
        "--library",
        root.to_str().unwrap(),
        "annotations",
        &id,
        "--format",
        "markdown",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("drop --format markdown"));
}

#[test]
fn settings_and_rules() {
    let setup = Setup::new();
    assert_eq!(
        setup.library(&["setting", "theme"]),
        json!({ "key": "theme", "value": null })
    );
    assert_eq!(
        setup.library(&["setting", "theme", "dusk"])["value"],
        "dusk"
    );
    assert_eq!(setup.library(&["setting", "theme"])["value"], "dusk");
    assert_eq!(
        setup.library(&["setting", "theme", "--clear"])["value"],
        Value::Null
    );
    assert_eq!(
        setup.library(&["setting", "metron_token", "a-token"])["value"],
        "configured"
    );

    let rule = setup.library(&["rules", "add", "series", "--min", "1"]);
    assert_eq!(rule["kind"], "series");
    let id = rule["id"].to_string();
    assert_eq!(setup.library(&["rules", "disable", &id])["enabled"], false);
    assert_eq!(setup.library(&["rules", "enable", &id])["enabled"], true);
    assert_eq!(setup.library(&["rules", "ls"])[0]["min_books"], 1);
    assert_eq!(
        setup.library(&["rules", "rm", &id]),
        json!({ "id": rule["id"] })
    );
}

#[test]
fn rules_preview_lists_books_of_one_title_in_the_same_order() {
    let setup = Setup::new();
    // Different authors, so each gets its own file on the Kobo.
    for (name, author) in [("minimal.epub", "Ann"), ("span-renumber.epub", "Bo")] {
        let id = setup.add(name);
        setup.library(&[
            "edit", &id, "--title", "Same", "--series", "Saga", "--author", author,
        ]);
        setup.send(&id);
    }
    setup.library(&["rules", "add", "series", "--min", "1"]);
    let planned = setup.library_on_kobo(&["rules", "preview"]);
    let ids: Vec<&str> = planned[0]["content_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.is_sorted(), "{ids:?}");
    for _ in 0..5 {
        assert_eq!(setup.library_on_kobo(&["rules", "preview"]), planned);
    }
    assert_eq!(
        setup.library_on_kobo(&["rules", "apply"]),
        json!({ "added": 2 })
    );
}

#[test]
fn reconcile_reports_what_it_did() {
    let setup = Setup::new();
    let id = setup.add("minimal.epub");
    setup.send(&id);
    let done = setup.library_on_kobo(&["reconcile"]);
    assert_eq!(done["reading"], 1);
    assert_eq!(done["places"], json!({ "to_reader": 0, "to_kobo": 0 }));
}

#[test]
fn genres_apply_prints_only_the_result() {
    let setup = Setup::new();
    let id = setup.add("minimal.epub");
    setup.library(&["edit", &id, "--tag", "sci-fi"]);
    let plan = setup.library(&["genres", "--library-only"]);
    assert_eq!(plan["tags"][0]["to"], "Science Fiction");
    assert_eq!(
        setup.library(&["genres", "--library-only", "--apply"]),
        json!({ "books": 1, "collections": 0 })
    );
    assert_eq!(
        setup.library(&["genres", "--library-only", "--apply"]),
        json!({ "books": 0, "collections": 0 })
    );
}

#[test]
fn commands_that_only_read_the_library() {
    let setup = Setup::new();
    let id = setup.add("minimal.epub");
    let folder = setup.dir.path().join("saved");
    for args in [
        &["check"][..],
        &["duplicates"],
        &["repair"],
        &["repair", "--apply"],
        &["review", &id],
        &["highlights"],
        &["search", "the", "--once"],
        &["save", "--to", folder.to_str().unwrap()],
    ] {
        setup.library(args);
    }
    setup.json(&["epub-info", fixture("epub/minimal.epub").to_str().unwrap()]);
}

#[test]
fn changing_a_kobo() {
    let setup = Setup::new();
    let id = setup.add("minimal.epub");
    let path = setup.send(&id);

    assert_eq!(
        setup.kobo(&["collection", "create", "Saga"])["changes"],
        json!([{ "kind": "create", "name": "Saga" }])
    );
    setup.kobo(&["collection", "add", "Saga", &path]);
    setup.kobo(&["collection", "remove", "Saga", &path]);
    setup.kobo(&["collection", "rename", "Saga", "Other"]);
    setup.kobo(&["collection", "delete", "Other"]);

    assert_eq!(
        setup.kobo(&["status", "finished", &path]),
        json!({ "updated": 1 })
    );

    // A book in a folder of its own, for `folders` to turn into a collection.
    fs::create_dir_all(setup.mount().join("Fantasy")).unwrap();
    fs::write(setup.mount().join("Fantasy/a.epub"), "x").unwrap();
    setup
        .db()
        .execute(
            "INSERT INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Accessibility, IsDownloaded, ReadStatus, ___PercentRead)
             VALUES ('file:///mnt/onboard/Fantasy/a.epub', 6, 'application/epub+zip', 'user', 'A', -1, 'true', 0, 0)",
            [],
        )
        .unwrap();
    let dry = setup.kobo(&["folders"]);
    assert_eq!(dry["applied"], false);
    assert!(!dry["folders"].as_array().unwrap().is_empty());
    assert_eq!(setup.kobo(&["folders", "--apply"])["applied"], true);

    // The bytes every AppleDouble file starts with.
    fs::write(setup.mount().join("._clutter"), [0, 5, 22, 7, 0, 2, 0, 0]).unwrap();
    assert_eq!(setup.kobo(&["tidy"]), json!({ "removed": 1 }));
    assert_eq!(
        setup.kobo(&["clean-images"]),
        json!({ "files": 0, "bytes": 0 })
    );
    assert_eq!(setup.kobo(&["merge-collections"]), json!({ "removed": 0 }));

    for command in [
        "ls",
        "collections",
        "check",
        "history",
        "stats",
        "duplicates",
    ] {
        setup.kobo(&[command]);
    }
    assert!(setup.kobo(&["report"])["model_name"].is_string());
    let file = setup.dir.path().join("report.json");
    let saved = setup.kobo(&["report", "--out", file.to_str().unwrap()]);
    assert_eq!(saved["path"], file.to_str().unwrap());
    serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap();

    assert!(!setup.kobo(&["backups"]).as_array().unwrap().is_empty());
    assert!(setup.kobo(&["restore"])["safety_backup"].is_string());

    let removed = setup.kobo(&["rm", &path]);
    assert!(removed[0]["result"]["Ok"].is_null());
    assert!(!setup.mount().join(&path).exists());
}
