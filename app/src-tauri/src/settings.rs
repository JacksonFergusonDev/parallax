//! The Settings window (Parallax › Settings…, ⌘,) and the app-wide settings
//! it changes. Values live in the library's settings table, except the backup
//! policy, which sits beside the backups so every write session applies it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parallax_core::comics::{
    COMIC_AUTOCONTRAST, COMIC_COLOUR_CONTRAST, COMIC_COLOUR_SEPARATION, COMIC_CROP, COMIC_DITHER,
    COMIC_MIDTONE_DARKENING, COMIC_SPREADS, COMIC_STRENGTHS, COMIC_UPSCALE,
};
use parallax_core::send::{
    KEPUB_CSS, KEPUB_FULLSCREEN_FIXES, KEPUB_HYPHENATION, KEPUB_SMART_PUNCTUATION,
};
use parallax_core::{kindle, kindle_email, layout};
use parallax_device_kobo::{
    BackupPolicy, FONT_SIZES, LINE_HEIGHTS, MARGINS, backups_size, delete_all_backups,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::reader::{self, ReaderSettings};
use crate::{AppState, CmdResult, about, err};

pub const THEME: &str = "theme";
/// Which view the main window opens on: the library unless this says otherwise.
pub const OPEN_VIEW: &str = "open_view";
/// The view the main window last showed, for `open_view = last`.
pub const LAST_VIEW: &str = "last_view";
/// `one` to read in a single window, replacing the book in it.
pub const READER_WINDOWS: &str = "reader_windows";
/// `off` to leave series alone when a Kobo connects.
pub const KOBO_SERIES: &str = "kobo_series";
/// `off` to stop grouping rules running on their own after sends and on connect.
pub const KOBO_RULES: &str = "kobo_rules";
/// `off` to leave books sent again at the start rather than where they were.
pub const KOBO_POSITIONS: &str = "kobo_positions";
/// `off` to keep the Kobo's place and the desktop reader's apart.
pub const KOBO_READER_SYNC: &str = "kobo_reader_sync";
/// `on` to eject the Kobo once books are sent.
pub const EJECT_AFTER_SEND: &str = "eject_after_send";
/// Where first-run setup stands: `started` once shown, then `skipped` or
/// `done`. Not a preference, so Reset leaves it alone.
pub const SETUP: &str = "setup";
/// Models, one per line, whose "not tested yet" notice was dismissed for
/// good. Like `setup`, Reset leaves it alone.
pub const KOBO_NOTICES: &str = "kobo_notices";

/// `on` to show saved searches in the library's filter bar.
pub const SAVED_SEARCHES_ON: &str = "library_saved_searches";
/// The saved searches themselves, as JSON the main window reads. Not a
/// preference, so Reset keeps them.
pub const SAVED_SEARCHES: &str = "saved_searches";

/// The event main and Settings windows get when a setting changes.
const CHANGED: &str = "setting-changed";
/// The windows that may hear about settings: never a reader.
const TRUSTED: [&str; 2] = ["main", LABEL];
pub const LABEL: &str = "settings";

enum Allowed {
    /// Free text up to this many characters.
    Text(usize),
    /// One of these; no value means the default.
    OneOf(&'static [&'static str]),
    /// A whole number in this range.
    Integer(i64, i64),
}

/// Settings the app may read and change, and what each may be.
const SETTINGS: [(&str, Allowed); 51] = [
    (parallax_core::enhance::GOOGLE_BOOKS_KEY, Allowed::Text(200)),
    (parallax_core::enhance::METRON_TOKEN, Allowed::Text(256)),
    (
        parallax_core::review::REVIEW_ON_ADD,
        Allowed::OneOf(&["off"]),
    ),
    (
        THEME,
        Allowed::OneOf(&["light", "dark", "sepia", "mist", "pine", "dusk", "contrast"]),
    ),
    (OPEN_VIEW, Allowed::OneOf(&["reading", "last"])),
    (LAST_VIEW, Allowed::OneOf(&["library", "device", "reading"])),
    (READER_WINDOWS, Allowed::OneOf(&["one"])),
    (KOBO_SERIES, Allowed::OneOf(&["off"])),
    (kindle::KINDLE_PAGE_NUMBERS, Allowed::OneOf(&["off"])),
    (kindle::KINDLE_FREE_FROM_PHOTOS, Allowed::OneOf(&["off"])),
    (kindle_email::KINDLE_EMAIL_TO, Allowed::Text(254)),
    (kindle_email::SMTP_HOST, Allowed::Text(253)),
    (kindle_email::SMTP_PORT, Allowed::Integer(1, 65535)),
    (kindle_email::SMTP_USER, Allowed::Text(254)),
    (kindle_email::SMTP_FROM, Allowed::Text(254)),
    (kindle_email::SMTP_SECURITY, Allowed::OneOf(&["tls"])),
    (KOBO_RULES, Allowed::OneOf(&["off"])),
    (KOBO_POSITIONS, Allowed::OneOf(&["off"])),
    (KOBO_READER_SYNC, Allowed::OneOf(&["off"])),
    (
        parallax_core::firmware::KOBO_FIRMWARE_CHECK,
        Allowed::OneOf(&["on"]),
    ),
    (EJECT_AFTER_SEND, Allowed::OneOf(&["on"])),
    (SETUP, Allowed::OneOf(&["started", "skipped", "done"])),
    (KOBO_NOTICES, Allowed::Text(2000)),
    (crate::updates::AUTO, Allowed::OneOf(&["off"])),
    (crate::updates::DOWNLOAD, Allowed::OneOf(&["on"])),
    (crate::updates::SKIPPED, Allowed::Text(64)),
    (parallax_library::COMICS_KIND, Allowed::OneOf(&["comic"])),
    (
        COMIC_SPREADS,
        Allowed::OneOf(&["keep_whole", "whole_then_halves"]),
    ),
    (COMIC_CROP, Allowed::OneOf(&["on"])),
    (COMIC_AUTOCONTRAST, Allowed::OneOf(&["on"])),
    (COMIC_UPSCALE, Allowed::OneOf(&["on"])),
    (COMIC_DITHER, Allowed::OneOf(&["off"])),
    (COMIC_COLOUR_SEPARATION, Allowed::OneOf(&COMIC_STRENGTHS)),
    (COMIC_COLOUR_CONTRAST, Allowed::OneOf(&["off"])),
    (COMIC_MIDTONE_DARKENING, Allowed::OneOf(&COMIC_STRENGTHS)),
    (KEPUB_HYPHENATION, Allowed::OneOf(&["on", "off"])),
    (KEPUB_SMART_PUNCTUATION, Allowed::OneOf(&["on"])),
    (KEPUB_FULLSCREEN_FIXES, Allowed::OneOf(&["on"])),
    (KEPUB_CSS, Allowed::Text(4000)),
    (SAVED_SEARCHES_ON, Allowed::OneOf(&["on"])),
    (SAVED_SEARCHES, Allowed::Text(20_000)),
    (parallax_search::SETTING, Allowed::OneOf(&["on", "off"])),
    (parallax_core::export::EXPORT_OPTIONS, Allowed::Text(1000)),
    (parallax_core::watch::WATCH_FOLDER, Allowed::Text(1024)),
    (
        parallax_core::watch::WATCH_FOLDER_TRASH,
        Allowed::OneOf(&["on"]),
    ),
    (layout::KOBO_LAYOUT, Allowed::OneOf(&["on"])),
    (layout::KOBO_LAYOUT_FONT, Allowed::Text(80)),
    (
        layout::KOBO_LAYOUT_SIZE,
        Allowed::Integer(*FONT_SIZES.start(), *FONT_SIZES.end()),
    ),
    (
        layout::KOBO_LAYOUT_LINE_HEIGHT,
        Allowed::OneOf(&LINE_HEIGHTS),
    ),
    (
        layout::KOBO_LAYOUT_MARGINS,
        Allowed::Integer(*MARGINS.start(), *MARGINS.end()),
    ),
    (
        layout::KOBO_LAYOUT_ALIGNMENT,
        Allowed::OneOf(&["left", "justify"]),
    ),
];

/// Settings that are preferences, which Reset puts back. Credentials stay.
const PREFERENCES: [&str; 38] = [
    parallax_search::SETTING,
    parallax_core::review::REVIEW_ON_ADD,
    THEME,
    OPEN_VIEW,
    LAST_VIEW,
    READER_WINDOWS,
    KOBO_SERIES,
    KOBO_RULES,
    KOBO_POSITIONS,
    KOBO_READER_SYNC,
    parallax_core::firmware::KOBO_FIRMWARE_CHECK,
    EJECT_AFTER_SEND,
    kindle::KINDLE_PAGE_NUMBERS,
    kindle::KINDLE_FREE_FROM_PHOTOS,
    crate::updates::AUTO,
    parallax_library::COMICS_KIND,
    COMIC_SPREADS,
    COMIC_CROP,
    COMIC_AUTOCONTRAST,
    COMIC_UPSCALE,
    COMIC_DITHER,
    COMIC_COLOUR_SEPARATION,
    COMIC_COLOUR_CONTRAST,
    COMIC_MIDTONE_DARKENING,
    KEPUB_HYPHENATION,
    KEPUB_SMART_PUNCTUATION,
    KEPUB_FULLSCREEN_FIXES,
    KEPUB_CSS,
    parallax_core::watch::WATCH_FOLDER,
    parallax_core::watch::WATCH_FOLDER_TRASH,
    SAVED_SEARCHES_ON,
    parallax_core::export::EXPORT_OPTIONS,
    layout::KOBO_LAYOUT,
    layout::KOBO_LAYOUT_FONT,
    layout::KOBO_LAYOUT_SIZE,
    layout::KOBO_LAYOUT_LINE_HEIGHT,
    layout::KOBO_LAYOUT_MARGINS,
    layout::KOBO_LAYOUT_ALIGNMENT,
];

/// `value` trimmed, with empty meaning the default, if `key` may hold it.
fn checked(key: &str, value: Option<String>) -> CmdResult<Option<String>> {
    let (_, allowed) = SETTINGS
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(|| format!("unknown setting {key}"))?;
    let value = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    match (allowed, &value) {
        (_, None) => Ok(None),
        (Allowed::Text(max), Some(v)) if v.chars().count() <= *max => Ok(value),
        (Allowed::OneOf(values), Some(v)) if values.contains(&v.as_str()) => Ok(value),
        (Allowed::Integer(min, max), Some(v))
            if v.parse::<i64>().is_ok_and(|n| (*min..=*max).contains(&n)) =>
        {
            Ok(value)
        }
        _ => Err(format!("{key} can't be set to that")),
    }
}

/// The whole app's appearance. Readers follow it unless they choose otherwise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppTheme {
    /// Light or dark as macOS is.
    #[default]
    System,
    Light,
    Dark,
    Sepia,
    Mist,
    Pine,
    Dusk,
    /// Stronger text and borders, light or dark as macOS is.
    Contrast,
}

impl AppTheme {
    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            Some("sepia") => Self::Sepia,
            Some("mist") => Self::Mist,
            Some("pine") => Self::Pine,
            Some("dusk") => Self::Dusk,
            Some("contrast") => Self::Contrast,
            _ => Self::System,
        }
    }

    /// The saved theme.
    pub fn saved(state: &AppState) -> Self {
        Self::parse(state.library().setting(THEME).ok().flatten().as_deref())
    }

    /// The window appearance macOS draws title bars and controls in, which
    /// is also what `prefers-color-scheme` reports to every window.
    #[cfg(not(target_os = "linux"))]
    fn native(self) -> Option<tauri::Theme> {
        match self {
            Self::Light | Self::Sepia | Self::Mist => Some(tauri::Theme::Light),
            Self::Dark | Self::Pine | Self::Dusk => Some(tauri::Theme::Dark),
            Self::System | Self::Contrast => None,
        }
    }
}

/// Puts the saved theme on the app's windows. Leave GTK's native theme to
/// the desktop so switching back to System follows the live OS preference.
pub fn apply_theme(app: &AppHandle, theme: AppTheme) {
    #[cfg(not(target_os = "linux"))]
    app.set_theme(theme.native());
    #[cfg(target_os = "linux")]
    let _ = (app, theme);
}

/// Tells the main and Settings windows, and sends theme changes to About and readers.
fn announce(app: &AppHandle, key: &str, value: Option<&str>) {
    #[derive(Clone, Serialize)]
    struct Changed<'a> {
        key: &'a str,
        value: Option<&'a str>,
    }
    for label in TRUSTED {
        let _ = app.emit_to(
            EventTarget::webview_window(label),
            CHANGED,
            Changed { key, value },
        );
    }
    if key == THEME {
        let theme = AppTheme::parse(value);
        apply_theme(app, theme);
        about::push_theme(app, theme);
        reader::push_app_theme(app, theme);
    }
}

#[tauri::command]
pub fn setting_get(state: State<AppState>, key: String) -> CmdResult<Option<String>> {
    checked(&key, None)?;
    state
        .library()
        .setting(&key)
        .map(|value| visible_setting(&key, value))
        .map_err(err)
}

fn visible_setting(key: &str, value: Option<String>) -> Option<String> {
    if key == parallax_core::enhance::METRON_TOKEN {
        value.map(|_| "configured".to_owned())
    } else {
        value
    }
}

#[tauri::command]
pub fn setting_set(
    app: AppHandle,
    state: State<AppState>,
    key: String,
    value: Option<String>,
) -> CmdResult<()> {
    store(&app, &state, &key, value)
}

/// Checks and saves a setting, and tells the windows that follow settings.
pub fn store(app: &AppHandle, state: &AppState, key: &str, value: Option<String>) -> CmdResult<()> {
    let value = checked(key, value)?;
    state
        .library()
        .set_setting(key, value.as_deref())
        .map_err(err)?;
    announce(app, key, visible_setting(key, value).as_deref());
    Ok(())
}

/// Every setting, for the Settings window to start from.
#[tauri::command]
pub fn settings_all(state: State<AppState>) -> CmdResult<BTreeMap<String, Option<String>>> {
    let lib = state.library();
    SETTINGS
        .iter()
        .map(|(key, _)| {
            Ok((
                (*key).to_owned(),
                visible_setting(key, lib.setting(key).map_err(err)?),
            ))
        })
        .collect()
}

/// Puts every preference back to its default: the reader's appearance and
/// the backup policy too. Credentials stay.
#[tauri::command]
pub async fn settings_reset(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    {
        let lib = state.library();
        for key in PREFERENCES {
            lib.set_setting(key, None).map_err(err)?;
        }
    }
    for key in PREFERENCES {
        announce(&app, key, None);
    }
    reader::store_settings(&app, &state, ReaderSettings::default(), None).await?;
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || BackupPolicy::default().save(&root))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Whether an exported archive may carry `key`: a preference, but not a
/// folder on this Mac or which view was open last. Credentials aren't
/// preferences, so they never leave.
fn portable(key: &str) -> bool {
    // Whether to spend disk space on a search index is each computer's choice.
    (PREFERENCES.contains(&key)
        && key != parallax_core::watch::WATCH_FOLDER
        && key != LAST_VIEW
        && key != parallax_search::SETTING)
        || key == SAVED_SEARCHES
        || key == reader::SETTINGS_KEY
}

/// The settings an export carries: each portable one you've changed from
/// its default, the reader's appearance included.
pub fn portable_settings(lib: &parallax_library::Library) -> CmdResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for key in PREFERENCES
        .iter()
        .chain(&[SAVED_SEARCHES, reader::SETTINGS_KEY])
        .filter(|k| portable(k))
    {
        if let Some(value) = lib.setting(key).map_err(err)? {
            out.insert((*key).to_owned(), value);
        }
    }
    Ok(out)
}

/// Uses settings from an exported archive, each checked as if you'd chosen
/// it. Ones this version doesn't know or can't take are skipped; the rest
/// replace yours. Returns how many were used.
pub async fn apply_portable(
    app: &AppHandle,
    state: &AppState,
    settings: BTreeMap<String, String>,
) -> CmdResult<usize> {
    let mut used = 0;
    for (key, value) in settings {
        if !portable(&key) {
            continue;
        }
        if key == reader::SETTINGS_KEY {
            if let Ok(reader) = serde_json::from_str::<ReaderSettings>(&value)
                && reader::store_settings(app, state, reader, None)
                    .await
                    .is_ok()
            {
                used += 1;
            }
        } else if store(app, state, &key, Some(value)).is_ok() {
            used += 1;
        }
    }
    Ok(used)
}

#[derive(Serialize)]
pub struct BackupSettings {
    policy: BackupPolicy,
    /// What the backup folder takes now.
    used_bytes: u64,
}

fn backup_settings_at(root: PathBuf) -> BackupSettings {
    BackupSettings {
        policy: BackupPolicy::load(&root),
        used_bytes: backups_size(&root),
    }
}

#[tauri::command]
pub async fn backup_settings(state: State<'_, AppState>) -> CmdResult<BackupSettings> {
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || backup_settings_at(root))
        .await
        .map_err(err)
}

/// Saves the policy and applies it now, which may delete older backups.
#[tauri::command]
pub async fn backup_settings_set(
    state: State<'_, AppState>,
    policy: BackupPolicy,
) -> CmdResult<BackupSettings> {
    if policy.max_bytes.is_some_and(|max| max < 1_000_000) {
        return Err("the backup limit must be at least 1 MB".to_owned());
    }
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        policy.save(&root).map_err(err)?;
        Ok(backup_settings_at(root))
    })
    .await
    .map_err(err)?
}

/// Deletes every backup. The Settings window confirms first.
#[tauri::command]
pub async fn backup_delete_all(state: State<'_, AppState>) -> CmdResult<BackupSettings> {
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        delete_all_backups(&root).map_err(err)?;
        Ok(backup_settings_at(root))
    })
    .await
    .map_err(err)?
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Folder {
    Library,
    Backups,
    Data,
}

/// Opens one of the app's own folders in the system file manager.
#[tauri::command]
pub fn show_folder(state: State<AppState>, folder: Folder) -> CmdResult<()> {
    let data = parallax_core::app_data::data_dir().map_err(err)?;
    let path = match folder {
        Folder::Library => data.join("library"),
        Folder::Backups => state.backup_root.clone(),
        Folder::Data => data,
    };
    std::fs::create_dir_all(&path).map_err(err)?;
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(err)?;
    Ok(())
}

/// The appearance new and open books use.
#[tauri::command]
pub fn reader_settings_get(state: State<AppState>) -> ReaderSettings {
    reader::saved_settings(&state.library())
}

#[tauri::command]
pub async fn reader_settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: ReaderSettings,
) -> CmdResult<()> {
    reader::store_settings(&app, &state, settings, None).await
}

/// Opens the Settings window, or brings it forward.
pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        return window.set_focus();
    }
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings.html".into()))
        .title("Settings")
        .inner_size(680.0, 600.0)
        .min_inner_size(560.0, 460.0)
        .minimizable(false)
        .maximizable(false)
        // Shown once its settings are on screen, like the main window.
        .visible(false)
        .build()?;
    #[cfg(not(target_os = "macos"))]
    let _ = window.remove_menu();
    Ok(())
}

/// Whether `key` is set to `value`; an unreadable setting is its default.
pub fn is(state: &AppState, key: &str, value: &str) -> bool {
    state.library().setting(key).ok().flatten().as_deref() == Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_carry_preferences_but_not_credentials_or_paths() {
        assert!(portable(THEME));
        assert!(portable(reader::SETTINGS_KEY));
        assert!(portable(SAVED_SEARCHES));
        assert!(portable(KEPUB_CSS));
        for key in [
            parallax_core::enhance::GOOGLE_BOOKS_KEY,
            parallax_core::enhance::METRON_TOKEN,
            kindle_email::SMTP_USER,
            kindle_email::KINDLE_EMAIL_TO,
            parallax_core::watch::WATCH_FOLDER,
            LAST_VIEW,
            SETUP,
            crate::updates::SKIPPED,
        ] {
            assert!(!portable(key), "{key}");
        }
    }

    #[test]
    fn settings_hold_only_what_they_allow() {
        assert_eq!(
            checked(THEME, Some(" sepia ".into())),
            Ok(Some("sepia".into()))
        );
        assert_eq!(checked(THEME, Some(String::new())), Ok(None));
        assert!(checked(THEME, Some("neon".into())).is_err());
        assert!(checked("password", Some("x".into())).is_err());
        assert!(
            checked(
                parallax_core::enhance::GOOGLE_BOOKS_KEY,
                Some("k".repeat(201))
            )
            .is_err()
        );
        assert_eq!(
            checked(KOBO_RULES, Some("off".into())),
            Ok(Some("off".into()))
        );
        assert!(checked(KOBO_RULES, Some("on".into())).is_err());
    }

    #[test]
    fn numbers_stay_in_range() {
        let size = layout::KOBO_LAYOUT_SIZE;
        assert_eq!(checked(size, Some("24".into())), Ok(Some("24".into())));
        assert!(checked(size, Some("9".into())).is_err());
        assert!(checked(size, Some("big".into())).is_err());
        assert!(checked(layout::KOBO_LAYOUT_MARGINS, Some("17".into())).is_err());
    }

    #[test]
    fn setup_survives_reset() {
        assert_eq!(checked(SETUP, Some("done".into())), Ok(Some("done".into())));
        assert!(checked(SETUP, Some("later".into())).is_err());
        assert!(!PREFERENCES.contains(&SETUP));
        assert!(!PREFERENCES.contains(&KOBO_NOTICES));
        assert!(!PREFERENCES.contains(&SAVED_SEARCHES));
    }

    #[test]
    fn comic_strengths_are_percentages_the_pipeline_reads() {
        for key in [COMIC_COLOUR_SEPARATION, COMIC_MIDTONE_DARKENING] {
            for value in COMIC_STRENGTHS {
                assert_eq!(checked(key, Some(value.into())), Ok(Some(value.into())));
                assert!(value.parse::<u8>().is_ok_and(|v| v <= 200));
            }
            assert!(checked(key, Some("100".into())).is_err(), "unset is 100");
            assert!(checked(key, Some("300".into())).is_err());
        }
    }

    #[test]
    fn every_comic_page_setting_is_a_preference() {
        for key in parallax_core::comics::COMIC_PAGE_SETTINGS {
            assert!(PREFERENCES.contains(&key), "{key}");
        }
    }

    #[test]
    fn every_preference_is_a_setting() {
        for key in PREFERENCES {
            assert!(SETTINGS.iter().any(|(k, _)| *k == key), "{key}");
        }
    }

    // Linux leaves the native appearance to the desktop, so `native` is
    // only defined elsewhere.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn themes_set_the_native_appearance() {
        assert_eq!(
            AppTheme::parse(Some("sepia")).native(),
            Some(tauri::Theme::Light)
        );
        assert_eq!(
            AppTheme::parse(Some("dark")).native(),
            Some(tauri::Theme::Dark)
        );
        assert_eq!(AppTheme::parse(Some("contrast")).native(), None);
    }

    #[test]
    fn fixed_palettes_round_trip_through_settings() {
        for (value, theme) in [
            ("mist", AppTheme::Mist),
            ("pine", AppTheme::Pine),
            ("dusk", AppTheme::Dusk),
        ] {
            let saved = checked(THEME, Some(value.into())).unwrap();
            assert_eq!(AppTheme::parse(saved.as_deref()), theme);
            assert_eq!(serde_json::to_value(theme).unwrap(), value);
        }
    }

    #[test]
    fn no_saved_theme_follows_the_system() {
        assert_eq!(AppTheme::parse(None), AppTheme::System);
    }
}
