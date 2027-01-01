//! `library highlights` lists, searches and exports, keeping stdout to the
//! JSON payload with `--json`.

use std::path::Path;
use std::process::{Command, Output};

use parallax_library::{BookId, HighlightColor};

fn run(library: &Path, args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(library)
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn json(library: &Path, args: &[&str]) -> serde_json::Value {
    let mut all = args.to_vec();
    all.push("--json");
    serde_json::from_slice(&run(library, &all).stdout).unwrap()
}

#[test]
fn lists_searches_and_exports() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("lib");
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
    run(&library, &["add", book.to_str().unwrap()]);
    {
        let lib = parallax_library::Library::open(&library).unwrap();
        let id = lib.books().unwrap()[0].id;
        lib.save_reader_highlight(
            id,
            None,
            &parallax_library::HighlightDraft {
                cfi: "epubcfi(/6/2!/4/2,/1:0,/1:5)".into(),
                href: "c1.xhtml".into(),
                fraction: 0.0,
                text: "Hello".into(),
                note: Some("A splendid opening".into()),
                color: HighlightColor::Yellow,
            },
        )
        .unwrap();
    }

    let all = json(&library, &["highlights"]);
    assert_eq!(all[0].get("key"), None, "it would hold a device's serial");
    assert_eq!(all[0]["note"], "A splendid opening");
    assert!(all[0]["title"].is_string());
    assert_eq!(
        json(&library, &["highlights", "SPLENDID"])
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        json(&library, &["highlights", "nothing"])
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let listed = run(&library, &["highlights", "--source", "parallax"]);
    assert!(String::from_utf8_lossy(&listed.stdout).contains("1 highlight\n"));

    let out = dir.path().join("vault");
    let args = [
        "highlights",
        "--export",
        "folder",
        "--out",
        out.to_str().unwrap(),
    ];
    let first = json(&library, &args);
    assert_eq!(first["highlights"], 1);
    assert_eq!(first["folder"]["created"].as_array().unwrap().len(), 1);
    let second = json(&library, &args);
    assert_eq!(second["folder"]["unchanged"].as_array().unwrap().len(), 1);

    let csv = dir.path().join("h.csv");
    run(
        &library,
        &[
            "highlights",
            "--export",
            "csv",
            "--out",
            csv.to_str().unwrap(),
        ],
    );
    assert!(
        std::fs::read_to_string(csv)
            .unwrap()
            .contains("A splendid opening")
    );
}

/// An EPUB with nothing in it but its title.
fn epub(dir: &Path, title: &str) -> std::path::PathBuf {
    let path = dir.join(format!("{title}.epub"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, body) in [
        ("mimetype", "application/epub+zip".to_owned()),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "content.opf",
            format!(
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:identifier id="u">urn:x:{title}</dc:identifier></metadata><manifest/><spine/></package>"#
            ),
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// A library with a highlight in each book: a short one in Alpha and, with
/// `big`, one too big to write under the file size limit below in Beta.
fn two_books(dir: &Path, big: bool) -> std::path::PathBuf {
    let library = dir.join("lib");
    for title in ["Alpha", "Beta"] {
        run(&library, &["add", epub(dir, title).to_str().unwrap()]);
    }
    let lib = parallax_library::Library::open(&library).unwrap();
    for book in lib.books().unwrap() {
        let long = big && book.title == "Beta";
        highlight(
            &lib,
            book.id,
            if long {
                "x".repeat(300_000)
            } else {
                "Short.".into()
            },
        );
    }
    library
}

fn highlight(lib: &parallax_library::Library, book: BookId, text: String) {
    lib.save_reader_highlight(
        book,
        None,
        &parallax_library::HighlightDraft {
            cfi: "epubcfi(/6/2!/4/2,/1:0,/1:5)".into(),
            href: "c1.xhtml".into(),
            fraction: 0.0,
            text,
            note: None,
            color: HighlightColor::Yellow,
        },
    )
    .unwrap();
}

/// Runs `library highlights` unable to write a file bigger than 100 KB. With
/// `survive`, the write fails; otherwise the process is killed during it.
#[cfg(unix)]
fn limited(library: &Path, args: &[&str], survive: bool) -> Output {
    let trap = if survive { "trap '' XFSZ; " } else { "" };
    Command::new("sh")
        .arg("-c")
        .arg(format!("{trap}ulimit -f 200; exec \"$0\" \"$@\""))
        .arg(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(library)
        .arg("highlights")
        .args(args)
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn an_export_cut_off_leaves_no_partial_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_books(dir.path(), true);
    let vault = dir.path().join("vault");
    let args = ["--export", "folder", "--out", vault.to_str().unwrap()];
    assert!(!limited(&library, &args, false).status.success());
    assert!(
        !vault.join("Beta.md").exists(),
        "a partial file has its name"
    );

    let mut all = vec!["highlights"];
    all.extend(args);
    let done = json(&library, &all);
    assert_eq!(done["folder"]["created"], serde_json::json!(["Beta.md"]));
    assert!(std::fs::metadata(vault.join("Beta.md")).unwrap().len() > 300_000);
}

#[cfg(unix)]
#[test]
fn a_failed_folder_export_says_what_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_books(dir.path(), true);
    let vault = dir.path().join("vault");
    let out = limited(
        &library,
        &["--export", "folder", "--out", vault.to_str().unwrap()],
        true,
    );
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(message.contains("couldn't write Beta.md"), "{message}");
    assert!(message.contains("Already written: Alpha.md"), "{message}");
    assert_eq!(
        std::fs::read_dir(&vault).unwrap().count(),
        1,
        "no leftovers"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_export_keeps_the_earlier_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_books(dir.path(), true);
    let csv = dir.path().join("h.csv");
    std::fs::write(&csv, "the earlier export").unwrap();
    for survive in [true, false] {
        let out = limited(
            &library,
            &["--export", "csv", "--out", csv.to_str().unwrap(), "--force"],
            survive,
        );
        assert!(!out.status.success());
        assert_eq!(std::fs::read_to_string(&csv).unwrap(), "the earlier export");
    }
}

#[test]
fn replaces_a_file_only_when_asked_and_never_with_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_books(dir.path(), false);
    let csv = dir.path().join("h.csv");
    std::fs::write(&csv, "the earlier export").unwrap();
    let out = csv.to_str().unwrap();

    let refused = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(&library)
        .args(["highlights", "--export", "csv", "--out", out])
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force"));
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), "the earlier export");

    let none = run(
        &library,
        &[
            "highlights",
            "zzz",
            "--export",
            "csv",
            "--out",
            out,
            "--force",
        ],
    );
    assert!(String::from_utf8_lossy(&none.stdout).contains("No highlights found"));
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), "the earlier export");

    let done = run(
        &library,
        &[
            "highlights",
            "alpha",
            "--export",
            "csv",
            "--out",
            out,
            "--force",
        ],
    );
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(said.contains("saved 1 highlight from 1 book to"), "{said}");
    assert!(std::fs::read_to_string(&csv).unwrap().contains("Short."));
}

#[test]
fn a_filtered_folder_export_writes_whole_books() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_books(dir.path(), false);
    {
        let lib = parallax_library::Library::open(&library).unwrap();
        let alpha = lib
            .books()
            .unwrap()
            .into_iter()
            .find(|b| b.title == "Alpha")
            .unwrap();
        highlight(&lib, alpha.id, "Another one.".into());
    }
    let vault = dir.path().join("vault");
    let done = json(
        &library,
        &[
            "highlights",
            "another",
            "--export",
            "folder",
            "--out",
            vault.to_str().unwrap(),
        ],
    );
    assert_eq!(
        (&done["books"], &done["highlights"]),
        (&1.into(), &2.into())
    );
    let text = std::fs::read_to_string(vault.join("Alpha.md")).unwrap();
    assert!(
        text.contains("Short.") && text.contains("Another one."),
        "{text}"
    );
    assert!(!vault.join("Beta.md").exists());
}

#[test]
fn says_which_colours_there_are() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(dir.path())
        .args(["highlights", "--color", "teal"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(message.contains("yellow, green, blue, pink"), "{message}");
}
