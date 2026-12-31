//! The Settings window (Parallax › Settings…, ⌘,) and its commands. Saving
//! a setting and telling open windows is in [`crate::preferences`]; the backup
//! policy sits beside the backups instead, so every write session applies it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parallax_core::settings::ReaderSettings;
use parallax_device_kobo::{BackupPolicy, backups_size, delete_all_backups};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::windows::SETTINGS;
use crate::{AppState, CmdResult, err, preferences};

#[tauri::command]
pub fn setting_get(state: State<AppState>, key: String) -> CmdResult<Option<String>> {
    let setting = preferences::generic(&key)?;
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
    preferences::store(&app, &state, &key, value)
}

/// Every setting, for the Settings window to start from.
#[tauri::command]
pub fn settings_all(state: State<AppState>) -> CmdResult<BTreeMap<String, Option<String>>> {
    let lib = state.library();
    preferences::generics()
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
    preferences::reset(&app, &state).await?;
    let root = state.backup_root.clone();
    tauri::async_runtime::spawn_blocking(move || BackupPolicy::default().save(&root))
        .await
        .map_err(err)?
        .map_err(err)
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
    preferences::store_reader(&app, &state, settings, None).await
}

/// Opens the Settings window, or brings it forward.
pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        window.unminimize()?;
        return window.set_focus();
    }
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    let window = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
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
