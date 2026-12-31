//! `library setting` accepts what the app does and never shows a secret.

use std::path::Path;
use std::process::{Command, Output};

fn setting(library: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(library)
        .arg("setting")
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

/// What a command that should work printed.
fn ok(library: &Path, args: &[&str]) -> String {
    let out = setting(library, args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {stderr}");
    String::from_utf8(out.stdout).unwrap()
}

/// What a command that should be refused said.
fn refused(library: &Path, args: &[&str]) -> String {
    let out = setting(library, args);
    assert!(!out.status.success(), "{args:?}");
    assert!(out.stdout.is_empty());
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn settings_are_checked_before_they_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("lib");
    assert_eq!(ok(&library, &["theme"]), "\n");
    ok(&library, &["theme", "dusk"]);
    assert_eq!(ok(&library, &["theme"]), "dusk\n");

    assert!(refused(&library, &["theme", "neon"]).contains("theme can be one of light, dark"));
    assert_eq!(ok(&library, &["theme"]), "dusk\n");
    for height in ["NaN", "inf", "99"] {
        refused(&library, &["kobo_layout_line_height", height]);
    }
    assert_eq!(ok(&library, &["kobo_layout_line_height"]), "\n");

    ok(&library, &["theme", "--clear"]);
    assert_eq!(ok(&library, &["theme"]), "\n");
}

#[test]
fn an_unknown_setting_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("lib");
    for args in [&["them"][..], &["them", "dark"], &["them", "--clear"]] {
        assert!(refused(&library, args).contains("unknown setting them"));
    }
}

#[test]
fn the_documented_credentials_still_work() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("lib");
    ok(&library, &["google_books_key", "a-key"]);
    assert_eq!(ok(&library, &["google_books_key"]), "a-key\n");
    assert_eq!(ok(&library, &["metron_token", "a-token"]), "");
    assert_eq!(ok(&library, &["metron_token"]), "configured\n");
    let long = "s3cret".repeat(100);
    assert!(!refused(&library, &["metron_token", &long]).contains("s3cret"));
}
