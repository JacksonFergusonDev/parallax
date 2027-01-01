//! The library's settings: every key, what each may hold, what its default
//! means and who may see it. Values live in the library's settings table.
//!
//! Each setting is declared once, below, as a key that says how it reads: a
//! [`Switch`] as a `bool`, a [`Choice`] as its enum, and so on, so asking for
//! one that isn't there or as something else doesn't compile. [`SETTINGS`] is
//! made from the same declarations. The app's Settings window, Reset, exported
//! archives and `parallax-cli library setting` all follow it. Saved values
//! aren't checked again when read: whatever reads one treats anything
//! unexpected, such as a value a newer version saved, as the default or brings
//! it into range.
//!
//! Two things that look like settings aren't here. The backup policy sits
//! beside the backups so every write session applies it, and the SMTP
//! password is in the system keychain.
//!
//! This module imports no other core module, so any workflow can use it.

use std::collections::BTreeMap;
use std::fmt;

use parallax_device_kobo::{Alignment, FONT_SIZES, LINE_HEIGHTS, MARGINS};
use parallax_library::{ComicsKind, Library};
use parallax_types::OnOff;

mod appearance;
mod keys;
mod values;

pub use appearance::{AppTheme, ReaderSettings};
use keys::Scope::{Data, Kept, Local, Preference, Secret};
pub use keys::{Choice, Number, Reader, Scope, Switch, Text};
pub use values::{ComicSpreads, LastView, OpenView, ReaderWindows, SetupStage, SmtpSecurity};

/// Declares each setting's key, and [`SETTINGS`] from them all, so none can be
/// left off the list.
macro_rules! settings {
    ($($(#[$doc:meta])* $name:ident: $kind:ty = $key:expr;)+) => {
        $($(#[$doc])* pub const $name: $kind = $key;)+

        /// Every setting.
        pub const SETTINGS: &[Setting] = &[$($name.setting()),+];
    };
}

/// The percentages strength settings may hold; no value is 100.
const COMIC_STRENGTHS: [&str; 6] = ["0", "50", "75", "125", "150", "200"];

settings! {
    // The app's windows.

    /// The whole app's appearance.
    THEME: Choice<AppTheme> = Choice::without_first("theme", Preference);
    /// The appearance books open with, as JSON.
    READER: Reader = Reader::new("reader", Preference);
    /// Which view the main window opens on: the library unless this says
    /// otherwise.
    OPEN_VIEW: Choice<OpenView> = Choice::new("open_view", Preference);
    /// The view the main window last showed, for `open_view = last`.
    LAST_VIEW: Choice<LastView> = Choice::new("last_view", Local);
    /// `one` to read in a single window, replacing the book in it.
    READER_WINDOWS: Choice<ReaderWindows> = Choice::new("reader_windows", Preference);
    /// Shows saved searches in the library's filter bar.
    SAVED_SEARCHES_ON: Switch = Switch::off_unless_on("library_saved_searches", Preference);
    /// The saved searches themselves, as JSON the main window reads. Not a
    /// preference, so Reset keeps them.
    SAVED_SEARCHES: Text = Text::new("saved_searches", 20_000, Data);
    /// The export options the app last used, as JSON it reads back.
    EXPORT_OPTIONS: Text = Text::new("export_options", 1000, Preference);
    /// Where first-run setup stands. Not a preference, so Reset leaves it alone.
    SETUP: Choice<SetupStage> = Choice::new("setup", Kept);
    /// Models, one per line, whose "not tested yet" notice was dismissed for
    /// good. Like `setup`, Reset leaves it alone.
    KOBO_NOTICES: Text = Text::new("kobo_notices", 2000, Kept);

    // Updates.

    /// Checks for updates on launch and every day.
    UPDATES_AUTO: Switch = Switch::on_unless_off("updates_auto", Preference);
    /// Downloads updates an automatic check finds before offering them.
    UPDATES_DOWNLOAD: Switch = Switch::off_unless_on("updates_download", Preference);
    /// The version the user chose to skip. A newer one is still offered.
    UPDATES_SKIPPED: Text = Text::new("updates_skipped", 64, Kept);

    // Adding books and looking them up.

    /// The user's Google Books API key.
    GOOGLE_BOOKS_KEY: Text = Text::new("google_books_key", 200, Kept);
    /// The user's Metron API token.
    METRON_TOKEN: Text = Text::new("metron_token", 256, Secret);
    /// Reviews books after they're added.
    REVIEW_ON_ADD: Switch = Switch::on_unless_off("review_on_add", Preference);
    /// The folder to watch; unset watches nothing. A folder on this computer.
    WATCH_FOLDER: Text = Text::new("watch_folder", 1024, Local);
    /// Moves files to the Trash once they're in the library.
    WATCH_FOLDER_TRASH: Switch = Switch::off_unless_on("watch_folder_trash", Preference);
    /// Searches inside books. Whether to spend disk space on a search index is
    /// each computer's choice.
    SEARCH_INSIDE: Switch =
        Switch::on_or_off(parallax_search::SETTING, parallax_search::ON_BY_DEFAULT, Local);
    /// What comics that don't say are.
    COMICS_KIND: Choice<ComicsKind> = Choice::new(parallax_library::COMICS_KIND, Preference);

    // Kobo.

    /// Sorts out series when a Kobo connects.
    KOBO_SERIES: Switch = Switch::on_unless_off("kobo_series", Preference);
    /// Runs grouping rules on their own after sends and on connect.
    KOBO_RULES: Switch = Switch::on_unless_off("kobo_rules", Preference);
    /// Keeps your place in books sent again.
    KOBO_POSITIONS: Switch = Switch::on_unless_off("kobo_positions", Preference);
    /// Keeps the Kobo's place and the desktop reader's together.
    KOBO_READER_SYNC: Switch = Switch::on_unless_off("kobo_reader_sync", Preference);
    /// Asks Kobo about new software when a Kobo connects.
    KOBO_FIRMWARE_CHECK: Switch = Switch::off_unless_on("kobo_firmware_check", Preference);
    /// Ejects the Kobo once books are sent.
    EJECT_AFTER_SEND: Switch = Switch::off_unless_on("eject_after_send", Preference);
    /// Gives library books on a Kobo the layout when they have none of their
    /// own, each time a Kobo connects.
    KOBO_LAYOUT: Switch = Switch::off_unless_on("kobo_layout", Preference);
    KOBO_LAYOUT_FONT: Text = Text::new("kobo_layout_font", 80, Preference);
    KOBO_LAYOUT_SIZE: Number<i64> =
        Number::range("kobo_layout_size", *FONT_SIZES.start(), *FONT_SIZES.end(), Preference);
    KOBO_LAYOUT_LINE_HEIGHT: Number<f64> =
        Number::one_of("kobo_layout_line_height", &LINE_HEIGHTS, Preference);
    KOBO_LAYOUT_MARGINS: Number<i64> =
        Number::range("kobo_layout_margins", *MARGINS.start(), *MARGINS.end(), Preference);
    /// Unset is as the book sets it.
    KOBO_LAYOUT_ALIGNMENT: Choice<Alignment> =
        Choice::new("kobo_layout_alignment", Preference);

    // How books are converted for a Kobo.

    /// Forces hyphenation on or off in sent books; unset leaves it to the book
    /// and the Kobo.
    KEPUB_HYPHENATION: Choice<OnOff> = Choice::new("kepub_hyphenation", Preference);
    /// Smartens quotes, dashes and ellipses in sent books.
    KEPUB_SMART_PUNCTUATION: Switch =
        Switch::off_unless_on("kepub_smart_punctuation", Preference);
    /// Adds kepubify's full-screen reading fixes to sent books.
    KEPUB_FULLSCREEN_FIXES: Switch = Switch::off_unless_on("kepub_fullscreen_fixes", Preference);
    /// CSS added to every sent book, like calibre's `kobo_extra.css`.
    KEPUB_CSS: Text = Text::new("kepub_css", 4000, Preference);

    // Kindle.

    /// Page numbers (APNX) for sent books.
    KINDLE_PAGE_NUMBERS: Switch = Switch::on_unless_off("kindle_page_numbers", Preference);
    /// Stops macOS's photo import service when it holds an MTP Kindle.
    KINDLE_FREE_FROM_PHOTOS: Switch =
        Switch::on_unless_off("kindle_free_from_photos", Preference);
    KINDLE_EMAIL_TO: Text = Text::new("kindle_email_to", 254, Kept);
    SMTP_HOST: Text = Text::new("smtp_host", 253, Kept);
    SMTP_PORT: Number<u16> = Number::range("smtp_port", 1, 65535, Kept);
    SMTP_USER: Text = Text::new("smtp_user", 254, Kept);
    SMTP_FROM: Text = Text::new("smtp_from", 254, Kept);
    /// Unset is STARTTLS.
    SMTP_SECURITY: Choice<SmtpSecurity> = Choice::new("smtp_security", Kept);

    // Comic pages, on any device.

    /// Unset splits spreads.
    COMIC_SPREADS: Choice<ComicSpreads> = Choice::new("comic_spreads", Preference);
    COMIC_CROP: Switch = Switch::off_unless_on("comic_crop", Preference);
    COMIC_AUTOCONTRAST: Switch = Switch::off_unless_on("comic_autocontrast", Preference);
    COMIC_UPSCALE: Switch = Switch::off_unless_on("comic_upscale", Preference);
    /// Dithering of greyscale pages.
    COMIC_DITHER: Switch = Switch::on_unless_off("comic_dither", Preference);
    /// Colour pages on greyscale screens: colour separation strength, a
    /// percentage of the recommended strength, which is the default.
    COMIC_COLOUR_SEPARATION: Number<u8> =
        Number::one_of("comic_colour_separation", &COMIC_STRENGTHS, Preference);
    /// Colour pages on greyscale screens: contrast stretch.
    COMIC_COLOUR_CONTRAST: Switch =
        Switch::on_unless_off("comic_colour_contrast", Preference);
    /// Colour pages on greyscale screens: mid-tone darkening on mostly light
    /// pages, a percentage of the recommended amount, which is the default.
    COMIC_MIDTONE_DARKENING: Number<u8> =
        Number::one_of("comic_midtone_darkening", &COMIC_STRENGTHS, Preference);
}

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
            Allowed::OnOrOff { .. } => OnOff::parse(&value).is_some(),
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
    use parallax_types::TextEnum;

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
        assert_eq!(checked(THEME.key, " sepia "), Ok(Some("sepia".into())));
        assert_eq!(checked(THEME.key, ""), Ok(None));
        assert!(checked(THEME.key, "neon").is_err());
        assert_eq!(
            checked("password", "x"),
            Err(SettingError::Unknown("password".into()))
        );
        assert!(checked(GOOGLE_BOOKS_KEY.key, &"k".repeat(201)).is_err());
        assert_eq!(checked(KOBO_RULES.key, "off"), Ok(Some("off".into())));
        assert!(checked(KOBO_RULES.key, "on").is_err());
        assert_eq!(checked(KOBO_LAYOUT.key, "on"), Ok(Some("on".into())));
        assert!(checked(KOBO_LAYOUT.key, "off").is_err());
        assert_eq!(checked(SETUP.key, "done"), Ok(Some("done".into())));
        assert!(checked(SETUP.key, "later").is_err());
    }

    #[test]
    fn numbers_stay_in_range() {
        assert_eq!(checked(KOBO_LAYOUT_SIZE.key, "24"), Ok(Some("24".into())));
        assert!(checked(KOBO_LAYOUT_SIZE.key, "9").is_err());
        assert!(checked(KOBO_LAYOUT_SIZE.key, "big").is_err());
        assert!(checked(KOBO_LAYOUT_MARGINS.key, "17").is_err());
        for height in ["NaN", "inf", "99"] {
            assert!(checked(KOBO_LAYOUT_LINE_HEIGHT.key, height).is_err());
        }
    }

    #[test]
    fn comic_strengths_are_percentages_the_pipeline_reads() {
        for key in [COMIC_COLOUR_SEPARATION.key, COMIC_MIDTONE_DARKENING.key] {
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
        let saved = checked(READER.key, r#"{"fontSize":120}"#).unwrap().unwrap();
        assert!(saved.contains(r#""fontSize":120"#) && saved.contains(r#""theme":"auto""#));
        assert!(checked(READER.key, "large").is_err());
        assert_eq!(
            checked(READER.key, r#"{"fontSize":1000}"#),
            Err(SettingError::ReaderOutOfRange)
        );
    }

    #[test]
    fn errors_say_what_is_allowed_but_never_the_value() {
        for (key, value, message) in [
            (
                KOBO_RULES.key,
                "on",
                "kobo_rules can be off, or cleared to leave it on",
            ),
            (
                KOBO_LAYOUT.key,
                "yes",
                "kobo_layout can be on, or cleared to leave it off",
            ),
            (
                OPEN_VIEW.key,
                "shelf",
                "open_view can be one of reading, last, or cleared for the default",
            ),
            (
                KOBO_LAYOUT_SIZE.key,
                "9",
                "kobo_layout_size can be a whole number from 10 to 60, or cleared for the default",
            ),
        ] {
            assert_eq!(checked(key, value).unwrap_err().to_string(), message);
        }
        let token = "t".repeat(300);
        assert_eq!(
            checked(METRON_TOKEN.key, &token).unwrap_err().to_string(),
            "metron_token can be up to 256 characters long"
        );
    }

    #[test]
    fn a_secret_only_says_it_is_there() {
        let token = find(METRON_TOKEN.key).unwrap();
        assert_eq!(token.visible(Some("abc".into())), Some("configured".into()));
        assert_eq!(token.visible(None), None);
        let theme = find(THEME.key).unwrap();
        assert_eq!(theme.visible(Some("dark".into())), Some("dark".into()));
    }

    /// Every setting as its name, what it may hold, and whether Reset clears
    /// it, exports carry it and it's a secret. A change here is a change to
    /// what people have saved.
    #[test]
    fn each_setting_is_as_it_was_saved() {
        let expected = [
            (
                "theme",
                "one of light, dark, sepia, mist, pine, dusk, contrast, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "reader",
                "the reader's appearance as JSON",
                true,
                true,
                false,
            ),
            (
                "open_view",
                "one of reading, last, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "last_view",
                "one of library, device, reading, or cleared for the default",
                true,
                false,
                false,
            ),
            (
                "reader_windows",
                "one, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "library_saved_searches",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "saved_searches",
                "up to 20000 characters long",
                false,
                true,
                false,
            ),
            (
                "export_options",
                "up to 1000 characters long",
                true,
                true,
                false,
            ),
            (
                "setup",
                "one of started, skipped, done, or cleared for the default",
                false,
                false,
                false,
            ),
            (
                "kobo_notices",
                "up to 2000 characters long",
                false,
                false,
                false,
            ),
            (
                "updates_auto",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "updates_download",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "updates_skipped",
                "up to 64 characters long",
                false,
                false,
                false,
            ),
            (
                "google_books_key",
                "up to 200 characters long",
                false,
                false,
                false,
            ),
            (
                "metron_token",
                "up to 256 characters long",
                false,
                false,
                true,
            ),
            (
                "review_on_add",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "watch_folder",
                "up to 1024 characters long",
                true,
                false,
                false,
            ),
            (
                "watch_folder_trash",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "search_inside",
                "on or off, or cleared for the default, which is off",
                true,
                false,
                false,
            ),
            (
                "comics_kind",
                "comic, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kobo_series",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kobo_rules",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kobo_positions",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kobo_reader_sync",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kobo_firmware_check",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "eject_after_send",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "kobo_layout",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "kobo_layout_font",
                "up to 80 characters long",
                true,
                true,
                false,
            ),
            (
                "kobo_layout_size",
                "a whole number from 10 to 60, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kobo_layout_line_height",
                "one of 1.0, 1.05, 1.07, 1.1, 1.2, 1.35, 1.5, 1.7, 1.8, 2.0, 2.2, 2.4, 2.6, 2.8, 3.0, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kobo_layout_margins",
                "a whole number from 0 to 16, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kobo_layout_alignment",
                "one of left, justify, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kepub_hyphenation",
                "one of on, off, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "kepub_smart_punctuation",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "kepub_fullscreen_fixes",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            ("kepub_css", "up to 4000 characters long", true, true, false),
            (
                "kindle_page_numbers",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kindle_free_from_photos",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "kindle_email_to",
                "up to 254 characters long",
                false,
                false,
                false,
            ),
            (
                "smtp_host",
                "up to 253 characters long",
                false,
                false,
                false,
            ),
            (
                "smtp_port",
                "a whole number from 1 to 65535, or cleared for the default",
                false,
                false,
                false,
            ),
            (
                "smtp_user",
                "up to 254 characters long",
                false,
                false,
                false,
            ),
            (
                "smtp_from",
                "up to 254 characters long",
                false,
                false,
                false,
            ),
            (
                "smtp_security",
                "tls, or cleared for the default",
                false,
                false,
                false,
            ),
            (
                "comic_spreads",
                "one of keep_whole, whole_then_halves, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "comic_crop",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "comic_autocontrast",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "comic_upscale",
                "on, or cleared to leave it off",
                true,
                true,
                false,
            ),
            (
                "comic_dither",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "comic_colour_separation",
                "one of 0, 50, 75, 125, 150, 200, or cleared for the default",
                true,
                true,
                false,
            ),
            (
                "comic_colour_contrast",
                "off, or cleared to leave it on",
                true,
                true,
                false,
            ),
            (
                "comic_midtone_darkening",
                "one of 0, 50, 75, 125, 150, 200, or cleared for the default",
                true,
                true,
                false,
            ),
        ];
        let found: Vec<_> = SETTINGS
            .iter()
            .map(|s| {
                let allowed = s.allowed.to_string();
                (s.key, allowed, s.reset, s.exported, s.secret)
            })
            .collect();
        assert_eq!(
            found,
            expected.map(|(key, allowed, reset, exported, secret)| {
                (key, allowed.to_owned(), reset, exported, secret)
            })
        );
    }

    /// Every switch, with whether it's on with no value.
    const SWITCHES: &[(Switch, bool)] = &[
        (SAVED_SEARCHES_ON, false),
        (UPDATES_AUTO, true),
        (UPDATES_DOWNLOAD, false),
        (REVIEW_ON_ADD, true),
        (WATCH_FOLDER_TRASH, false),
        (SEARCH_INSIDE, false),
        (KOBO_SERIES, true),
        (KOBO_RULES, true),
        (KOBO_POSITIONS, true),
        (KOBO_READER_SYNC, true),
        (KOBO_FIRMWARE_CHECK, false),
        (EJECT_AFTER_SEND, false),
        (KOBO_LAYOUT, false),
        (KEPUB_SMART_PUNCTUATION, false),
        (KEPUB_FULLSCREEN_FIXES, false),
        (KINDLE_PAGE_NUMBERS, true),
        (KINDLE_FREE_FROM_PHOTOS, true),
        (COMIC_CROP, false),
        (COMIC_AUTOCONTRAST, false),
        (COMIC_UPSCALE, false),
        (COMIC_DITHER, true),
        (COMIC_COLOUR_CONTRAST, true),
    ];

    #[test]
    fn a_switch_leaves_its_default_only_for_the_value_it_saves() {
        let switches = SETTINGS.iter().filter(|setting| {
            matches!(
                setting.allowed,
                Allowed::OnUnlessOff | Allowed::OffUnlessOn | Allowed::OnOrOff { .. }
            )
        });
        assert!(
            switches
                .map(|s| s.key)
                .eq(SWITCHES.iter().map(|(s, _)| s.key))
        );
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for &(switch, default) in SWITCHES {
            let key = switch.key;
            assert_eq!(switch.is_on(&library), default, "{key}");
            for odd in ["", "1", "ON", "Off", " on", "later"] {
                library.set_setting(key, Some(odd)).unwrap();
                assert_eq!(switch.is_on(&library), default, "{key} {odd:?}");
                assert_eq!(switch.try_is_on(&library).unwrap(), default);
            }
            for (value, on) in [("on", true), ("off", false)] {
                library.set_setting(key, Some(value)).unwrap();
                assert_eq!(switch.is_on(&library), on, "{key} {value}");
                assert_eq!(switch.try_is_on(&library).unwrap(), on);
            }
        }
    }

    /// What `choice` reads for no value, for ones nothing saves, and for each
    /// of `values`.
    fn reads<T: TextEnum + PartialEq + std::fmt::Debug>(
        library: &Library,
        choice: Choice<T>,
        values: &[(&str, T)],
    ) {
        let key = choice.key;
        for odd in [None, Some(""), Some("later"), Some("ON"), Some(" on")] {
            library.set_setting(key, odd).unwrap();
            assert_eq!(choice.get(library), None, "{key} {odd:?}");
            assert_eq!(choice.try_get(library).unwrap(), None);
        }
        for &(text, value) in values {
            library.set_setting(key, Some(text)).unwrap();
            assert_eq!(choice.get(library), Some(value), "{key} {text}");
        }
    }

    #[test]
    fn a_choice_reads_only_its_own_values() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let l = &library;
        reads(
            l,
            OPEN_VIEW,
            &[("reading", OpenView::Reading), ("last", OpenView::Last)],
        );
        reads(
            l,
            LAST_VIEW,
            &[
                ("library", LastView::Library),
                ("device", LastView::Device),
                ("reading", LastView::Reading),
            ],
        );
        reads(l, READER_WINDOWS, &[("one", ReaderWindows::One)]);
        reads(
            l,
            SETUP,
            &[
                ("started", SetupStage::Started),
                ("skipped", SetupStage::Skipped),
                ("done", SetupStage::Done),
            ],
        );
        reads(l, COMICS_KIND, &[("comic", ComicsKind::Comic)]);
        reads(
            l,
            KOBO_LAYOUT_ALIGNMENT,
            &[("left", Alignment::Left), ("justify", Alignment::Justify)],
        );
        reads(
            l,
            KEPUB_HYPHENATION,
            &[("on", OnOff::On), ("off", OnOff::Off)],
        );
        reads(l, SMTP_SECURITY, &[("tls", SmtpSecurity::Tls)]);
        reads(
            l,
            COMIC_SPREADS,
            &[
                ("keep_whole", ComicSpreads::KeepWhole),
                ("whole_then_halves", ComicSpreads::WholeThenHalves),
            ],
        );
    }

    /// Text is read as it's saved; a number is read if it is one, in or out of
    /// what can be chosen.
    #[test]
    fn text_and_numbers_are_read_as_saved() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for text in [
            SAVED_SEARCHES,
            EXPORT_OPTIONS,
            KOBO_NOTICES,
            UPDATES_SKIPPED,
            GOOGLE_BOOKS_KEY,
            METRON_TOKEN,
            WATCH_FOLDER,
            KOBO_LAYOUT_FONT,
            KEPUB_CSS,
            KINDLE_EMAIL_TO,
            SMTP_HOST,
            SMTP_USER,
            SMTP_FROM,
        ] {
            for value in [None, Some(""), Some(" later ")] {
                library.set_setting(text.key, value).unwrap();
                assert_eq!(text.get(&library).as_deref(), value, "{}", text.key);
            }
        }
        for value in [None, Some(""), Some("later"), Some(" 12")] {
            library.set_setting(SMTP_PORT.key, value).unwrap();
            assert_eq!(SMTP_PORT.get(&library), None, "{value:?}");
        }
        library.set_setting(SMTP_PORT.key, Some("0")).unwrap();
        assert_eq!(SMTP_PORT.get(&library), Some(0));
    }

    #[test]
    fn exports_carry_changed_preferences_but_not_credentials_or_paths() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for (key, value) in [
            (THEME.key, "dark"),
            (READER.key, r#"{"fontSize":120}"#),
            (METRON_TOKEN.key, "token"),
            (SMTP_USER.key, "me"),
            (WATCH_FOLDER.key, "/books"),
        ] {
            library.set_setting(key, Some(value)).unwrap();
        }
        let carried: Vec<_> = exported(&library).unwrap().into_keys().collect();
        assert_eq!(carried, [READER.key, THEME.key]);
    }
}
