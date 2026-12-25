//! `library highlights` lists, searches and exports, keeping stdout to the
//! JSON payload with `--json`.

use std::path::Path;
use std::process::{Command, Output};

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
                color: "yellow".into(),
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
