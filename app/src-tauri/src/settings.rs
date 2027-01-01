//! The Settings window (Parallax › Settings…, ⌘,), its commands, and telling
//! open windows when a setting changes. What each setting may hold and how
//! it's treated is in [`parallax_core::settings`]; the backup policy sits
//! beside the backups instead, so every write session applies it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parallax_core::settings::{
    self, AppTheme, READER, ReaderSettings, SETTINGS, Setting, SettingError, THEME,
};
use parallax_device_kobo::{BackupPolicy, backups_size, delete_all_backups};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::{AppState, CmdResult, about, err, reader};

/// The event main and Settings windows get when a setting changes.
const CHANGED: &str = "setting-changed";
/// The windows that may hear about settings: never a reader.
const TRUSTED: [&str; 2] = ["main", LABEL];
pub const LABEL: &str = "settings";

/// The window appearance macOS draws title bars and controls in, which
/// is also what `prefers-color-scheme` reports to every window.
#[cfg(not(target_os = "linux"))]
fn native(theme: AppTheme) -> Option<tauri::Theme> {
    match theme {
        AppTheme::Light | AppTheme::Sepia | AppTheme::Mist => Some(tauri::Theme::Light),
        AppTheme::Dark | AppTheme::Pine | AppTheme::Dusk => Some(tauri::Theme::Dark),
        AppTheme::System | AppTheme::Contrast => None,
    }
}

/// Puts the saved theme on the app's windows. Leave GTK's native theme to
/// the desktop so switching back to System follows the live OS preference.
pub fn apply_theme(app: &AppHandle, theme: AppTheme) {
    #[cfg(not(target_os = "linux"))]
    app.set_theme(native(theme));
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

/// The setting called `key`, unless it's the reader's appearance: that has its
/// own commands, which also show it in open readers.
fn generic(key: &str) -> CmdResult<&'static Setting> {
    match settings::find(key) {
        Ok(setting) if setting.key == READER => Err(SettingError::Unknown(key.to_owned())),
        found => found,
    }
    .map_err(err)
}

/// Every setting [`generic`] finds.
fn generics() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|setting| setting.key != READER)
}

#[tauri::command]
pub fn setting_get(state: State<AppState>, key: String) -> CmdResult<Option<String>> {
    let setting = generic(&key)?;
    state
        .library()
        .setting(setting.key)
        .map(|value| setting.visible(value))
        .map_err(err)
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
    let setting = generic(key)?;
    let value = setting.check(value).map_err(err)?;
    state
        .library()
        .set_setting(key, value.as_deref())
        .map_err(err)?;
    announce(app, key, setting.visible(value).as_deref());
    Ok(())
}

/// Every setting, for the Settings window to start from.
#[tauri::command]
pub fn settings_all(state: State<AppState>) -> CmdResult<BTreeMap<String, Option<String>>> {
    let lib = state.library();
    generics()
        .map(|setting| {
            Ok((
                setting.key.to_owned(),
                setting.visible(lib.setting(setting.key).map_err(err)?),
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
        for setting in generics().filter(|setting| setting.reset) {
            lib.set_setting(setting.key, None).map_err(err)?;
        }
    }
    for setting in generics().filter(|setting| setting.reset) {
        announce(&app, setting.key, None);
    }
    reader::store_settings(&app, &state, ReaderSettings::default(), None).await?;
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || BackupPolicy::default().save(&root))
        .await
        .map_err(err)?
        .map_err(err)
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
        if !settings::find(&key).is_ok_and(|setting| setting.exported) {
            continue;
        }
        if key == READER {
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
    ReaderSettings::saved(&state.library())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_appearance_has_its_own_commands() {
        assert_eq!(generic(READER).unwrap_err(), "unknown setting reader");
        assert!(generics().all(|setting| generic(setting.key).is_ok()));
        assert_eq!(generics().count(), SETTINGS.len() - 1);
    }

    // Linux leaves the native appearance to the desktop, so `native` is
    // only defined elsewhere.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn themes_set_the_native_appearance() {
        assert_eq!(native(AppTheme::Sepia), Some(tauri::Theme::Light));
        assert_eq!(native(AppTheme::Dark), Some(tauri::Theme::Dark));
        assert_eq!(native(AppTheme::Contrast), None);
    }
}
