//! What a saved value means to whatever reads it, and above all one this
//! version didn't save: from a newer version, or edited by hand. Values are set
//! by their names, as they are on disk.

use parallax_core::kindle::email::EmailSettings;
use parallax_core::kobo::layout::saved_layout;
use parallax_core::kobo::send::kepub_options;
use parallax_core::settings::{AppTheme, ReaderSettings, exported, find};
use parallax_device_kobo::{Alignment, Layout};
use parallax_library::Library;

/// No value, then ones nothing saves: empty, unknown, in the wrong case and
/// with a space to spare.
const ODD: [Option<&str>; 6] = [
    None,
    Some(""),
    Some("later"),
    Some("ON"),
    Some("Off"),
    Some(" on"),
];

fn library() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    (dir, library)
}

fn set(library: &Library, key: &str, value: Option<&str>) {
    library.set_setting(key, value).unwrap();
}

#[test]
fn an_odd_theme_follows_the_system() {
    let (_dir, library) = library();
    for value in ODD.into_iter().chain([Some("system"), Some("Dark")]) {
        set(&library, "theme", value);
        assert_eq!(AppTheme::saved(&library), AppTheme::System, "{value:?}");
    }
    for (value, theme) in [
        ("light", AppTheme::Light),
        ("dark", AppTheme::Dark),
        ("sepia", AppTheme::Sepia),
        ("mist", AppTheme::Mist),
        ("pine", AppTheme::Pine),
        ("dusk", AppTheme::Dusk),
        ("contrast", AppTheme::Contrast),
    ] {
        set(&library, "theme", Some(value));
        assert_eq!(AppTheme::saved(&library), theme);
    }
    // "system" is what no value means, and isn't saved.
    assert!(find("theme").unwrap().check(Some("system".into())).is_err());
}

#[test]
fn odd_reader_settings_are_the_default() {
    let (_dir, library) = library();
    for value in ODD.into_iter().chain([Some(r#"{"theme":"neon"}"#)]) {
        set(&library, "reader", value);
        assert_eq!(
            ReaderSettings::saved(&library),
            ReaderSettings::default(),
            "{value:?}"
        );
    }
}

#[test]
fn odd_conversion_settings_change_nothing() {
    let (_dir, library) = library();
    for value in ODD {
        for key in [
            "kepub_hyphenation",
            "kepub_smart_punctuation",
            "kepub_fullscreen_fixes",
        ] {
            set(&library, key, value);
        }
        let options = kepub_options(&library);
        assert_eq!(options.hyphenate, None, "{value:?}");
        assert!(!options.smarten_punctuation, "{value:?}");
        assert!(!options.fullscreen_fixes, "{value:?}");
    }
    // CSS is whatever is saved, an empty text included.
    for value in [None, Some(""), Some("later")] {
        set(&library, "kepub_css", value);
        assert_eq!(kepub_options(&library).css.as_deref(), value);
    }
    for (value, hyphenate) in [("on", true), ("off", false)] {
        set(&library, "kepub_hyphenation", Some(value));
        assert_eq!(kepub_options(&library).hyphenate, Some(hyphenate));
    }
}

#[test]
fn odd_layout_settings_are_left_to_the_kobo() {
    let (_dir, library) = library();
    let parts = [
        "kobo_layout_size",
        "kobo_layout_line_height",
        "kobo_layout_margins",
        "kobo_layout_alignment",
    ];
    for value in ODD {
        for key in parts {
            set(&library, key, value);
        }
        assert_eq!(saved_layout(&library), Layout::default(), "{value:?}");
    }
    // A number outside what can be chosen is still read, for the writer to
    // bring into range.
    for key in parts {
        set(&library, key, Some("99"));
    }
    set(&library, "kobo_layout_font", Some(""));
    assert_eq!(
        saved_layout(&library),
        Layout {
            font_family: Some(String::new()),
            font_size: Some(99),
            line_height: Some(99.0),
            margins: Some(99),
            alignment: None,
        }
    );
    for (value, alignment) in [("left", Alignment::Left), ("justify", Alignment::Justify)] {
        set(&library, "kobo_layout_alignment", Some(value));
        assert_eq!(saved_layout(&library).alignment, Some(alignment));
    }
}

#[test]
fn odd_email_settings_are_read_as_they_are_or_not_at_all() {
    let (_dir, library) = library();
    let texts = [
        "kindle_email_to",
        "smtp_host",
        "smtp_user",
        "smtp_from",
        "smtp_port",
        "smtp_security",
    ];
    for value in ODD.into_iter().chain([Some("TLS"), Some("65536")]) {
        for key in texts {
            set(&library, key, value);
        }
        let email = EmailSettings::load(&library);
        let text = value.unwrap_or_default();
        assert_eq!(
            [&email.to, &email.host, &email.user, &email.from],
            [text; 4]
        );
        assert_eq!(email.port, None, "{value:?}");
        assert!(!email.tls, "{value:?}");
    }
    set(&library, "smtp_port", Some("0"));
    set(&library, "smtp_security", Some("tls"));
    let email = EmailSettings::load(&library);
    assert_eq!((email.port, email.tls), (Some(0), true));
}

#[test]
fn exports_carry_odd_values_as_they_are() {
    let (_dir, library) = library();
    for key in ["theme", "kobo_rules", "comic_spreads", "kepub_css"] {
        set(&library, key, Some("later"));
    }
    set(&library, "open_view", Some(""));
    let carried: Vec<_> = exported(&library).unwrap().into_iter().collect();
    let expected = [
        ("comic_spreads", "later"),
        ("kepub_css", "later"),
        ("kobo_rules", "later"),
        ("open_view", ""),
        ("theme", "later"),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()));
    assert_eq!(carried, expected);
    // Shown as saved, too.
    let shown = find("theme").unwrap().visible(Some("later".into()));
    assert_eq!(shown.as_deref(), Some("later"));
}
