//! `library search` on a temporary library; `--json` keeps stdout to the payload.
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn book(path: &Path) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, body) in [
        (
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
        ),
        (
            "book.opf",
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Tides</dc:title><dc:creator>A Writer</dc:creator></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#,
        ),
        (
            "a.xhtml",
            "<html><body><p>The sea kept its own &#x1b;[31mcounsel.</p></body></html>",
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn cli(library: &Path, args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .arg("library")
        .arg("--library")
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

#[test]
fn searches_inside_books() {
    let dir = tempfile::tempdir().unwrap();
    let epub = dir.path().join("tides.epub");
    book(&epub);
    let library = dir.path().join("library");
    cli(&library, &["add", epub.to_str().unwrap()]);

    let out = cli(&library, &["search", "--json", "sea", "kept"]);
    let results: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(results["total_books"], 1);
    let passage = &results["books"][0]["passages"][0];
    assert_eq!(passage["href"], "a.xhtml");
    assert!(passage["quote"].as_str().unwrap().contains("sea kept"));

    let shown = String::from_utf8(cli(&library, &["search", "own"]).stdout).unwrap();
    assert!(shown.contains("Tides"), "{shown}");
    assert!(
        !shown.contains('\u{1b}'),
        "book text reached the terminal raw"
    );

    let none = String::from_utf8(cli(&library, &["search", "\"kept sea\""]).stdout).unwrap();
    assert!(none.contains("no matches"), "{none}");
}
