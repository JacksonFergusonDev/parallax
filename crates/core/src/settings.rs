//! The library's settings: every key, what each may hold, what its default
//! means and who may see it. Values live in the library's settings table.
//!
//! [`SETTINGS`] is the one list. The app's Settings window, Reset, exported
//! archives and `parallax-cli library setting` all follow it, so adding a
//! setting takes a key and one entry there. Saved values aren't checked again
//! when read: whatever reads one treats anything unexpected, such as a value a
//! newer version saved, as the default or brings it into range.
//!
//! Two things that look like settings aren't here. The backup policy sits
//! beside the backups so every write session applies it, and the SMTP
//! password is in the system keychain.
//!
//! This module imports no other core module, so any workflow can use it.

use std::collections::BTreeMap;
use std::fmt;

use parallax_device_kobo::{FONT_SIZES, LINE_HEIGHTS, MARGINS};
use parallax_library::{COMICS_KIND, Library};
use parallax_search::{ON_BY_DEFAULT as SEARCH_ON_BY_DEFAULT, SETTING as SEARCH_INSIDE};

mod appearance;

pub use appearance::{AppTheme, ReaderSettings};

// The app's windows.

/// The whole app's appearance, an [`AppTheme`].
pub const THEME: &str = "theme";
/// The appearance books open with, a [`ReaderSettings`] as JSON.
pub const READER: &str = "reader";
/// Which view the main window opens on: the library unless this says otherwise.
pub const OPEN_VIEW: &str = "open_view";
/// The view the main window last showed, for `open_view = last`.
pub const LAST_VIEW: &str = "last_view";
/// `one` to read in a single window, replacing the book in it.
pub const READER_WINDOWS: &str = "reader_windows";
/// `on` to show saved searches in the library's filter bar.
pub const SAVED_SEARCHES_ON: &str = "library_saved_searches";
/// The saved searches themselves, as JSON the main window reads. Not a
/// preference, so Reset keeps them.
pub const SAVED_SEARCHES: &str = "saved_searches";
/// The export options the app last used, as JSON it reads back.
pub const EXPORT_OPTIONS: &str = "export_options";
/// Where first-run setup stands: `started` once shown, then `skipped` or
/// `done`. Not a preference, so Reset leaves it alone.
pub const SETUP: &str = "setup";
/// Models, one per line, whose "not tested yet" notice was dismissed for
/// good. Like `setup`, Reset leaves it alone.
pub const KOBO_NOTICES: &str = "kobo_notices";

// Updates.

/// `off` to stop checking for updates on launch and every day.
pub const UPDATES_AUTO: &str = "updates_auto";
/// `on` to download updates an automatic check finds before offering them.
pub const UPDATES_DOWNLOAD: &str = "updates_download";
/// The version the user chose to skip. A newer one is still offered.
pub const UPDATES_SKIPPED: &str = "updates_skipped";

// Adding books and looking them up.

/// Library setting holding the user's Google Books API key.
pub const GOOGLE_BOOKS_KEY: &str = "google_books_key";
/// Library setting holding the user's Metron API token.
pub const METRON_TOKEN: &str = "metron_token";
/// Library setting: "off" stops the review after adding books.
pub const REVIEW_ON_ADD: &str = "review_on_add";
/// The folder to watch; unset watches nothing.
pub const WATCH_FOLDER: &str = "watch_folder";
/// `on` to move files to the Trash once they're in the library.
pub const WATCH_FOLDER_TRASH: &str = "watch_folder_trash";

// Kobo.

/// `off` to leave series alone when a Kobo connects.
pub const KOBO_SERIES: &str = "kobo_series";
/// `off` to stop grouping rules running on their own after sends and on connect.
pub const KOBO_RULES: &str = "kobo_rules";
/// `off` to leave books sent again at the start rather than where they were.
pub const KOBO_POSITIONS: &str = "kobo_positions";
/// `off` to keep the Kobo's place and the desktop reader's apart.
pub const KOBO_READER_SYNC: &str = "kobo_reader_sync";
/// `on` to ask Kobo about new software when a Kobo connects.
pub const KOBO_FIRMWARE_CHECK: &str = "kobo_firmware_check";
/// `on` to eject the Kobo once books are sent.
pub const EJECT_AFTER_SEND: &str = "eject_after_send";
/// `on` to give library books on a Kobo the layout when they have none of
/// their own, each time a Kobo connects.
pub const KOBO_LAYOUT: &str = "kobo_layout";
pub const KOBO_LAYOUT_FONT: &str = "kobo_layout_font";
pub const KOBO_LAYOUT_SIZE: &str = "kobo_layout_size";
pub const KOBO_LAYOUT_LINE_HEIGHT: &str = "kobo_layout_line_height";
pub const KOBO_LAYOUT_MARGINS: &str = "kobo_layout_margins";
/// `left` or `justify`; unset is as the book sets it.
pub const KOBO_LAYOUT_ALIGNMENT: &str = "kobo_layout_alignment";

// How books are converted for a Kobo.

/// Hyphenation in sent books: `on` or `off` forces it; unset leaves it to
/// the book and the Kobo.
pub const KEPUB_HYPHENATION: &str = "kepub_hyphenation";
/// `on` to smarten quotes, dashes and ellipses in sent books.
pub const KEPUB_SMART_PUNCTUATION: &str = "kepub_smart_punctuation";
/// `on` to add kepubify's full-screen reading fixes to sent books.
pub const KEPUB_FULLSCREEN_FIXES: &str = "kepub_fullscreen_fixes";
/// CSS added to every sent book, like calibre's `kobo_extra.css`.
pub const KEPUB_CSS: &str = "kepub_css";

// Kindle.

/// Page numbers (APNX) for sent books; on unless "off".
pub const KINDLE_PAGE_NUMBERS: &str = "kindle_page_numbers";
/// Stop macOS's photo import service when it holds an MTP Kindle; on unless
/// "off".
pub const KINDLE_FREE_FROM_PHOTOS: &str = "kindle_free_from_photos";
pub const KINDLE_EMAIL_TO: &str = "kindle_email_to";
pub const SMTP_HOST: &str = "smtp_host";
pub const SMTP_PORT: &str = "smtp_port";
pub const SMTP_USER: &str = "smtp_user";
pub const SMTP_FROM: &str = "smtp_from";
/// "starttls" (the default) or "tls".
pub const SMTP_SECURITY: &str = "smtp_security";

// Comic pages, on any device.

pub const COMIC_SPREADS: &str = "comic_spreads";
pub const COMIC_CROP: &str = "comic_crop";
pub const COMIC_AUTOCONTRAST: &str = "comic_autocontrast";
pub const COMIC_UPSCALE: &str = "comic_upscale";
/// Dithering of greyscale pages; on unless set to "off".
pub const COMIC_DITHER: &str = "comic_dither";
/// Colour pages on greyscale screens: colour separation strength, a
/// percentage of the recommended strength, which is the default.
pub const COMIC_COLOUR_SEPARATION: &str = "comic_colour_separation";
/// Colour pages on greyscale screens: contrast stretch; on unless "off".
pub const COMIC_COLOUR_CONTRAST: &str = "comic_colour_contrast";
/// Colour pages on greyscale screens: mid-tone darkening on mostly light
/// pages, a percentage of the recommended amount, which is the default.
pub const COMIC_MIDTONE_DARKENING: &str = "comic_midtone_darkening";
/// The percentages strength settings may hold; no value is 100.
const COMIC_STRENGTHS: [&str; 6] = ["0", "50", "75", "125", "150", "200"];

/// What a setting may hold. No value always means the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    /// A switch that is on unless it's `off`, the only value it's saved with.
    OnUnlessOff,
    /// A switch that is off unless it's `on`, the only value it's saved with.
    OffUnlessOn,
    /// A switch that may be saved either way; no value means `default`.
    OnOrOff { default: bool },
    /// One of these.
    OneOf(&'static [&'static str]),
    /// A whole number in this range.
    Integer(i64, i64),
    /// Free text up to this many characters.
    Text(usize),
    /// A [`ReaderSettings`] as JSON.
    Reader,
}

/// Completes "`key` can be …".
impl fmt::Display for Allowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnUnlessOff => write!(f, "off, or cleared to leave it on"),
            Self::OffUnlessOn => write!(f, "on, or cleared to leave it off"),
            Self::OnOrOff { default } => {
                let default = if *default { "on" } else { "off" };
                write!(
                    f,
                    "on or off, or cleared for the default, which is {default}"
                )
            }
            Self::OneOf([only]) => write!(f, "{only}, or cleared for the default"),
            Self::OneOf(values) => {
                write!(
                    f,
                    "one of {}, or cleared for the default",
                    values.join(", ")
                )
            }
            Self::Integer(min, max) => {
                write!(
                    f,
                    "a whole number from {min} to {max}, or cleared for the default"
                )
            }
            Self::Text(max) => write!(f, "up to {max} characters long"),
            Self::Reader => write!(f, "the reader's appearance as JSON"),
        }
    }
}

/// One setting and how it's treated.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    pub key: &'static str,
    pub allowed: Allowed,
    /// Reset puts it back to its default.
    pub reset: bool,
    /// Exported archives carry it.
    pub exported: bool,
    /// It can be replaced but never shown.
    pub secret: bool,
}

/// A preference: Reset clears it and exports carry it.
const fn preference(key: &'static str, allowed: Allowed) -> Setting {
    Setting {
        key,
        allowed,
        reset: true,
        exported: true,
        secret: false,
    }
}

/// Something kept for this library, such as an account or what's been
/// dismissed: Reset leaves it and exports don't carry it.
const fn kept(key: &'static str, allowed: Allowed) -> Setting {
    Setting {
        reset: false,
        exported: false,
        ..preference(key, allowed)
    }
}

/// A preference about this computer, which Reset clears but exports don't
/// carry.
const fn local(key: &'static str, allowed: Allowed) -> Setting {
    Setting {
        exported: false,
        ..preference(key, allowed)
    }
}

/// Every setting.
pub const SETTINGS: &[Setting] = {
    use Allowed::{Integer, OffUnlessOn, OnOrOff, OnUnlessOff, OneOf, Reader, Text};
    &[
        preference(
            THEME,
            OneOf(&["light", "dark", "sepia", "mist", "pine", "dusk", "contrast"]),
        ),
        preference(READER, Reader),
        preference(OPEN_VIEW, OneOf(&["reading", "last"])),
        local(LAST_VIEW, OneOf(&["library", "device", "reading"])),
        preference(READER_WINDOWS, OneOf(&["one"])),
        preference(SAVED_SEARCHES_ON, OffUnlessOn),
        Setting {
            reset: false,
            ..preference(SAVED_SEARCHES, Text(20_000))
        },
        preference(EXPORT_OPTIONS, Text(1000)),
        kept(SETUP, OneOf(&["started", "skipped", "done"])),
        kept(KOBO_NOTICES, Text(2000)),
        preference(UPDATES_AUTO, OnUnlessOff),
        kept(UPDATES_DOWNLOAD, OffUnlessOn),
        kept(UPDATES_SKIPPED, Text(64)),
        kept(GOOGLE_BOOKS_KEY, Text(200)),
        Setting {
            secret: true,
            ..kept(METRON_TOKEN, Text(256))
        },
        preference(REVIEW_ON_ADD, OnUnlessOff),
        // A folder on this computer.
        local(WATCH_FOLDER, Text(1024)),
        preference(WATCH_FOLDER_TRASH, OffUnlessOn),
        // Whether to spend disk space on a search index is each computer's
        // choice.
        local(
            SEARCH_INSIDE,
            OnOrOff {
                default: SEARCH_ON_BY_DEFAULT,
            },
        ),
        preference(COMICS_KIND, OneOf(&["comic"])),
        preference(KOBO_SERIES, OnUnlessOff),
        preference(KOBO_RULES, OnUnlessOff),
        preference(KOBO_POSITIONS, OnUnlessOff),
        preference(KOBO_READER_SYNC, OnUnlessOff),
        preference(KOBO_FIRMWARE_CHECK, OffUnlessOn),
        preference(EJECT_AFTER_SEND, OffUnlessOn),
        preference(KOBO_LAYOUT, OffUnlessOn),
        preference(KOBO_LAYOUT_FONT, Text(80)),
        preference(
            KOBO_LAYOUT_SIZE,
            Integer(*FONT_SIZES.start(), *FONT_SIZES.end()),
        ),
        preference(KOBO_LAYOUT_LINE_HEIGHT, OneOf(&LINE_HEIGHTS)),
        preference(
            KOBO_LAYOUT_MARGINS,
            Integer(*MARGINS.start(), *MARGINS.end()),
        ),
        preference(KOBO_LAYOUT_ALIGNMENT, OneOf(&["left", "justify"])),
        preference(KEPUB_HYPHENATION, OneOf(&["on", "off"])),
        preference(KEPUB_SMART_PUNCTUATION, OffUnlessOn),
        preference(KEPUB_FULLSCREEN_FIXES, OffUnlessOn),
        preference(KEPUB_CSS, Text(4000)),
        preference(KINDLE_PAGE_NUMBERS, OnUnlessOff),
        preference(KINDLE_FREE_FROM_PHOTOS, OnUnlessOff),
        kept(KINDLE_EMAIL_TO, Text(254)),
        kept(SMTP_HOST, Text(253)),
        kept(SMTP_PORT, Integer(1, 65535)),
        kept(SMTP_USER, Text(254)),
        kept(SMTP_FROM, Text(254)),
        kept(SMTP_SECURITY, OneOf(&["tls"])),
        preference(COMIC_SPREADS, OneOf(&["keep_whole", "whole_then_halves"])),
        preference(COMIC_CROP, OffUnlessOn),
        preference(COMIC_AUTOCONTRAST, OffUnlessOn),
        preference(COMIC_UPSCALE, OffUnlessOn),
        preference(COMIC_DITHER, OnUnlessOff),
        preference(COMIC_COLOUR_SEPARATION, OneOf(&COMIC_STRENGTHS)),
        preference(COMIC_COLOUR_CONTRAST, OnUnlessOff),
        preference(COMIC_MIDTONE_DARKENING, OneOf(&COMIC_STRENGTHS)),
    ]
};

/// Why a setting can't be read or changed. Never says what the refused value
/// was, as it may be a credential.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingError {
    #[error("unknown setting {0}")]
    Unknown(String),
    #[error("{key} can be {allowed}")]
    NotAllowed { key: &'static str, allowed: Allowed },
    #[error("those reader settings are out of range")]
    ReaderOutOfRange,
}

/// The setting called `key`.
pub fn find(key: &str) -> Result<&'static Setting, SettingError> {
    SETTINGS
        .iter()
        .find(|setting| setting.key == key)
        .ok_or_else(|| SettingError::Unknown(key.to_owned()))
}

impl Setting {
    /// `value` as it should be saved, if this setting may hold it: trimmed,
    /// with empty meaning the default.
    pub fn check(&self, value: Option<String>) -> Result<Option<String>, SettingError> {
        let Some(value) = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let refused = SettingError::NotAllowed {
            key: self.key,
            allowed: self.allowed,
        };
        let fits = match self.allowed {
            Allowed::OnUnlessOff => value == "off",
            Allowed::OffUnlessOn => value == "on",
            Allowed::OnOrOff { .. } => value == "on" || value == "off",
            Allowed::OneOf(values) => values.contains(&value.as_str()),
            Allowed::Integer(min, max) => value
                .parse::<i64>()
                .is_ok_and(|number| (min..=max).contains(&number)),
            Allowed::Text(max) => value.chars().count() <= max,
            Allowed::Reader => {
                let settings: ReaderSettings =
                    serde_json::from_str(&value).map_err(|_| refused.clone())?;
                settings.check()?;
                return serde_json::to_string(&settings)
                    .map(Some)
                    .map_err(|_| refused);
            }
        };
        if fits { Ok(Some(value)) } else { Err(refused) }
    }

    /// `value` as it may be shown: a secret only says that it's there.
    pub fn visible(&self, value: Option<String>) -> Option<String> {
        if self.secret {
            value.map(|_| "configured".to_owned())
        } else {
            value
        }
    }
}

/// The saved value of `key`; an unreadable setting is its default.
pub fn read(library: &Library, key: &str) -> Option<String> {
    library.setting(key).ok().flatten()
}

/// Whether the switch `key` is on; an unreadable setting is its default.
/// `key` must be a switch in [`SETTINGS`].
pub fn is_on(library: &Library, key: &str) -> bool {
    means_on(key, read(library, key).as_deref())
}

/// [`is_on`], for work that should stop rather than carry on with the default
/// when the library can't be read.
pub fn try_is_on(library: &Library, key: &str) -> parallax_library::Result<bool> {
    Ok(means_on(key, library.setting(key)?.as_deref()))
}

/// A switch saved with one value only leaves its default for that value, so an
/// unexpected value is the default too. Asking about anything but a switch is a
/// mistake in the caller, and is off in a release build.
fn means_on(key: &str, value: Option<&str>) -> bool {
    match find(key).map(|setting| setting.allowed) {
        Ok(Allowed::OnUnlessOff) => value != Some("off"),
        Ok(Allowed::OffUnlessOn) => value == Some("on"),
        // As `parallax_search` reads its own setting.
        Ok(Allowed::OnOrOff { default }) => value.map_or(default, |value| value == "on"),
        _ => {
            debug_assert!(false, "{key} isn't a switch in SETTINGS");
            false
        }
    }
}

/// The settings an export carries: each exported one you've changed from its
/// default, the reader's appearance included.
pub fn exported(library: &Library) -> parallax_library::Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for setting in SETTINGS.iter().filter(|setting| setting.exported) {
        if let Some(value) = library.setting(setting.key)? {
            out.insert(setting.key.to_owned(), value);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(key: &str, value: &str) -> Result<Option<String>, SettingError> {
        find(key)?.check(Some(value.to_owned()))
    }

    fn keys(which: impl Fn(&Setting) -> bool) -> Vec<&'static str> {
        SETTINGS
            .iter()
            .filter(|s| which(s))
            .map(|s| s.key)
            .collect()
    }

    /// Kept in the settings table, but the library's own.
    #[test]
    fn the_highest_book_id_is_not_a_setting() {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::open(dir.path()).unwrap();
        let epub = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/epub/minimal.epub");
        library.import(&epub).unwrap();
        let key = "highest_book_id";
        assert_eq!(library.setting(key).unwrap().as_deref(), Some("1"));
        assert!(find(key).is_err());
        assert!(exported(&library).unwrap().is_empty());
    }

    /// Every setting that isn't an ordinary preference. Adding a key here is
    /// a decision about someone's credentials, folders or data.
    #[test]
    fn only_these_are_kept_from_reset_or_exports() {
        assert_eq!(
            keys(|s| !s.reset && !s.exported),
            [
                "setup",
                "kobo_notices",
                "updates_download",
                "updates_skipped",
                "google_books_key",
                "metron_token",
                "kindle_email_to",
                "smtp_host",
                "smtp_port",
                "smtp_user",
                "smtp_from",
                "smtp_security",
            ]
        );
        assert_eq!(keys(|s| !s.reset && s.exported), ["saved_searches"]);
        assert_eq!(
            keys(|s| s.reset && !s.exported),
            ["last_view", "watch_folder", "search_inside"]
        );
        assert_eq!(keys(|s| s.secret), ["metron_token"]);
    }

    #[test]
    fn each_key_has_one_entry() {
        let all: std::collections::HashSet<_> = SETTINGS.iter().map(|s| s.key).collect();
        assert_eq!(all.len(), SETTINGS.len());
    }

    #[test]
    fn settings_hold_only_what_they_allow() {
        assert_eq!(checked(THEME, " sepia "), Ok(Some("sepia".into())));
        assert_eq!(checked(THEME, ""), Ok(None));
        assert!(checked(THEME, "neon").is_err());
        assert_eq!(
            checked("password", "x"),
            Err(SettingError::Unknown("password".into()))
        );
        assert!(checked(GOOGLE_BOOKS_KEY, &"k".repeat(201)).is_err());
        assert_eq!(checked(KOBO_RULES, "off"), Ok(Some("off".into())));
        assert!(checked(KOBO_RULES, "on").is_err());
        assert_eq!(checked(KOBO_LAYOUT, "on"), Ok(Some("on".into())));
        assert!(checked(KOBO_LAYOUT, "off").is_err());
        assert_eq!(checked(SETUP, "done"), Ok(Some("done".into())));
        assert!(checked(SETUP, "later").is_err());
    }

    #[test]
    fn numbers_stay_in_range() {
        assert_eq!(checked(KOBO_LAYOUT_SIZE, "24"), Ok(Some("24".into())));
        assert!(checked(KOBO_LAYOUT_SIZE, "9").is_err());
        assert!(checked(KOBO_LAYOUT_SIZE, "big").is_err());
        assert!(checked(KOBO_LAYOUT_MARGINS, "17").is_err());
        for height in ["NaN", "inf", "99"] {
            assert!(checked(KOBO_LAYOUT_LINE_HEIGHT, height).is_err());
        }
    }

    #[test]
    fn comic_strengths_are_percentages_the_pipeline_reads() {
        for key in [COMIC_COLOUR_SEPARATION, COMIC_MIDTONE_DARKENING] {
            for value in COMIC_STRENGTHS {
                assert_eq!(checked(key, value), Ok(Some(value.into())));
                assert!(value.parse::<u8>().is_ok_and(|v| v <= 200));
            }
            assert!(checked(key, "100").is_err(), "unset is 100");
            assert!(checked(key, "300").is_err());
        }
    }

    #[test]
    fn the_reader_setting_is_checked_like_the_app_does() {
        let saved = checked(READER, r#"{"fontSize":120}"#).unwrap().unwrap();
        assert!(saved.contains(r#""fontSize":120"#) && saved.contains(r#""theme":"auto""#));
        assert!(checked(READER, "large").is_err());
        assert_eq!(
            checked(READER, r#"{"fontSize":1000}"#),
            Err(SettingError::ReaderOutOfRange)
        );
    }

    #[test]
    fn errors_say_what_is_allowed_but_never_the_value() {
        for (key, value, message) in [
            (
                KOBO_RULES,
                "on",
                "kobo_rules can be off, or cleared to leave it on",
            ),
            (
                KOBO_LAYOUT,
                "yes",
                "kobo_layout can be on, or cleared to leave it off",
            ),
            (
                OPEN_VIEW,
                "shelf",
                "open_view can be one of reading, last, or cleared for the default",
            ),
            (
                KOBO_LAYOUT_SIZE,
                "9",
                "kobo_layout_size can be a whole number from 10 to 60, or cleared for the default",
            ),
        ] {
            assert_eq!(checked(key, value).unwrap_err().to_string(), message);
        }
        let token = "t".repeat(300);
        assert_eq!(
            checked(METRON_TOKEN, &token).unwrap_err().to_string(),
            "metron_token can be up to 256 characters long"
        );
    }

    #[test]
    fn a_secret_only_says_it_is_there() {
        let token = find(METRON_TOKEN).unwrap();
        assert_eq!(token.visible(Some("abc".into())), Some("configured".into()));
        assert_eq!(token.visible(None), None);
        let theme = find(THEME).unwrap();
        assert_eq!(theme.visible(Some("dark".into())), Some("dark".into()));
    }

    #[test]
    fn a_switch_leaves_its_default_only_for_the_value_it_saves() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for (key, default, changed) in [(KOBO_RULES, true, "off"), (KOBO_LAYOUT, false, "on")] {
            assert_eq!(is_on(&library, key), default);
            for odd in ["", "1", "ON", "Off"] {
                library.set_setting(key, Some(odd)).unwrap();
                assert_eq!(is_on(&library, key), default, "{key} {odd}");
            }
            library.set_setting(key, Some(changed)).unwrap();
            assert_eq!(is_on(&library, key), !default);
            assert_eq!(try_is_on(&library, key).unwrap(), !default);
        }
    }

    #[test]
    fn searching_inside_books_follows_the_search_crates_default() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        assert_eq!(is_on(&library, SEARCH_INSIDE), SEARCH_ON_BY_DEFAULT);
        for (value, on) in [("on", true), ("off", false)] {
            assert_eq!(checked(SEARCH_INSIDE, value), Ok(Some(value.into())));
            library.set_setting(SEARCH_INSIDE, Some(value)).unwrap();
            assert_eq!(is_on(&library, SEARCH_INSIDE), on);
        }
        assert!(checked(SEARCH_INSIDE, "yes").is_err());
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "theme isn't a switch")]
    fn only_a_switch_can_be_on() {
        means_on(THEME, None);
    }

    #[test]
    fn exports_carry_changed_preferences_but_not_credentials_or_paths() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for (key, value) in [
            (THEME, "dark"),
            (READER, r#"{"fontSize":120}"#),
            (METRON_TOKEN, "token"),
            (SMTP_USER, "me"),
            (WATCH_FOLDER, "/books"),
        ] {
            library.set_setting(key, Some(value)).unwrap();
        }
        let carried: Vec<_> = exported(&library).unwrap().into_keys().collect();
        assert_eq!(carried, [READER, THEME]);
    }
}
