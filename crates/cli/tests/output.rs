//! Exercise the real binary with captured streams and an isolated local library.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use parallax_library::{BookId, Library};
use tempfile::TempDir;

fn run(root: &Path, args: &[&str], force_color: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_parallax-cli"));
    cmd.args(["library", "--library"])
        .arg(root)
        .args(args)
        .env_remove("CLICOLOR_FORCE")
        .env_remove("FORCE_COLOR")
        .env_remove("NO_COLOR");
    if force_color {
        cmd.env("CLICOLOR_FORCE", "1");
    } else {
        cmd.env("NO_COLOR", "1");
    }
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn library() -> (TempDir, BookId, String) {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path()).unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
    let imported = lib.import(&fixture).unwrap();
    let parallax_library::ImportOutcome::Added { book, .. } = imported else {
        panic!("fresh library")
    };
    let title = format!("長い題名 — Café {}", "A long book title ".repeat(10));
    let mut edit = book.edit();
    edit.title.clone_from(&title);
    edit.authors = vec!["Zoë 著者".into()];
    let saved = lib.update(book.id, &edit).unwrap();
    (dir, book.id, saved.title)
}

#[test]
fn library_and_backups_survive_the_name_change() {
    let home = tempfile::tempdir().unwrap();
    let support = if cfg!(target_os = "macos") {
        home.path().join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        home.path().to_path_buf()
    } else {
        home.path().join(".local/share")
    };
    let legacy = support.join("dev.erc.companion");
    let current = support.join("dev.parallax.app");
    fs::create_dir_all(legacy.join("device-backups")).unwrap();
    fs::write(legacy.join("device-backups/policy.json"), b"{}").unwrap();
    let (library, id, title) = library();
    fs::rename(library.path(), legacy.join("library")).unwrap();

    let list = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_parallax-cli"));
        command
            .current_dir(home.path())
            .env_remove("PARALLAX_DATA_DIR")
            .env("HOME", home.path())
            .env("XDG_DATA_HOME", "relative-xdg-data");
        if cfg!(windows) {
            // Roaming AppData comes from the Known Folder API, not APPDATA.
            command.env("PARALLAX_DATA_DIR", &current);
        }
        let output = command.args(["library", "ls", "--json"]).output().unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        let books: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(books[0]["id"], id.get());
        assert_eq!(books[0]["title"], title);
    };
    list();
    assert!(!legacy.exists());
    assert!(current.join("device-backups/policy.json").is_file());

    // If another installation recreated the previous directory, keep both.
    fs::create_dir(&legacy).unwrap();
    list();
    assert!(legacy.is_dir());
}

#[test]
fn data_dir_env_overrides_default_library_location() {
    let data = tempfile::tempdir().unwrap();
    let (library, id, title) = library();
    fs::rename(library.path(), data.path().join("library")).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .env("PARALLAX_DATA_DIR", data.path())
        .args(["library", "ls", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let books: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(books[0]["id"], id.get());
    assert_eq!(books[0]["title"], title);
}

#[test]
fn piped_book_table_preserves_long_unicode_metadata_without_ansi() {
    let (dir, _, title) = library();
    let output = run(dir.path(), &["ls"], false);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Title"));
    assert!(text.contains("Authors"));
    assert!(text.contains(&title));
    assert!(text.contains("Zoë 著者"));
    assert!(!text.contains('\x1b'));
    assert!(output.stderr.is_empty());
}

#[test]
fn json_is_unstyled_and_has_no_table_or_progress_even_when_color_is_forced() {
    let (dir, id, title) = library();
    let output = run(dir.path(), &["ls", "--json"], true);
    let books: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(books[0]["id"], id.get());
    assert_eq!(books[0]["title"], title);
    assert!(!output.stdout.contains(&0x1b));
    assert!(output.stderr.is_empty());
}

#[test]
fn rule_table_has_readable_statuses_and_json_retains_original_fields() {
    let dir = tempfile::tempdir().unwrap();
    run(dir.path(), &["rules", "add", "series", "--min", "2"], false);
    let output = run(dir.path(), &["rules", "ls"], false);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Minimum books"));
    assert!(text.contains("series"));
    assert!(text.contains("enabled"));
    assert!(!text.contains('\x1b'));
    let output = run(dir.path(), &["rules", "ls", "--json"], true);
    let rules: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(rules[0]["min_books"], 2);
    assert_eq!(rules[0]["enabled"], true);
}

#[test]
fn empty_library_keeps_a_useful_summary_and_empty_json_array() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["ls"], false);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "0 books\n");
    let output = run(dir.path(), &["ls", "--json"], true);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!([])
    );
}

fn amazon_fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/amazon/book.azw3")
}

fn add(root: &Path, file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(root)
        .arg("add")
        .arg(file)
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

/// Goes through the real child process, as the app does.
#[test]
fn adding_an_amazon_book_converts_it_in_a_child_process() {
    let dir = tempfile::tempdir().unwrap();
    let first = String::from_utf8(add(dir.path(), &amazon_fixture()).stdout).unwrap();
    assert!(first.contains("added #1 Amazon Fixture"), "{first}");
    let second = String::from_utf8(add(dir.path(), &amazon_fixture()).stdout).unwrap();
    assert!(second.contains("already in library"), "{second}");
}

#[test]
fn exported_epub_keeps_metadata_edits_across_cli_invocations() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Édition originale.epub");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
    fs::copy(fixture, &input).unwrap();
    let added = add(dir.path(), &input);
    assert!(
        added.status.success() && added.stderr.is_empty(),
        "{added:?}"
    );
    let books: serde_json::Value =
        serde_json::from_slice(&run(dir.path(), &["ls", "--json"], false).stdout).unwrap();
    let id = books[0]["id"].as_i64().unwrap().to_string();
    let original_title = books[0]["title"].as_str().unwrap();

    let title = "Café — 改訂版";
    let author = "Zoë 著者";
    run(
        dir.path(),
        &["edit", &id, "--title", title, "--author", author],
        false,
    );
    let exported = dir.path().join("Édition revue.epub");
    run(
        dir.path(),
        &["export", &id, exported.to_str().unwrap()],
        false,
    );

    let read_title_and_authors = |file: &Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
            .args(["epub-info", "--json"])
            .arg(file)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let edited = read_title_and_authors(&exported);
    assert_eq!(edited["metadata"]["title"], title);
    assert_eq!(edited["metadata"]["authors"], serde_json::json!([author]));
    assert_eq!(
        read_title_and_authors(&input)["metadata"]["title"],
        original_title
    );
}

#[test]
fn a_drm_book_is_refused_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("locked.kfx");
    std::fs::write(&locked, b"\xeaDRMION\xee rest of the file").unwrap();
    let stderr = String::from_utf8(add(dir.path(), &locked).stderr).unwrap();
    assert!(stderr.contains("DRM-protected"), "{stderr}");
}
