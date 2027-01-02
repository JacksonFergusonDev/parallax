//! The Settings window (Parallax › Settings…, ⌘,) and its commands. Saving
//! a setting and telling open windows is in [`crate::preferences`]; the backup
//! policy sits beside the backups instead, so every write session applies it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parallax_core::settings::ReaderSettings;
use parallax_device_kobo::{BackupPolicy, backups_size, delete_all_backups};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, WebviewUrl, WebviewWindowBuilder};

use crate::app_windows::WindowLabel;
use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::preferences;
use crate::state::AppState;

#[tauri::command]
pub async fn setting_get(state: State<'_, AppState>, key: String) -> CmdResult<Option<String>> {
    let setting = preferences::generic(&key)?;
    state
        .library
        .run_blocking(|lib| {
            lib.setting(setting.key)
                .map(|value| setting.visible(value))
                .map_err(err)
        })
        .await
}

#[tauri::command]
pub async fn setting_set(app: AppHandle, key: String, value: Option<String>) -> CmdResult<()> {
    blocking(move || preferences::store(&app, &key, value)).await
}

/// Every setting, for the Settings window to start from.
#[tauri::command]
pub async fn settings_all(
    state: State<'_, AppState>,
) -> CmdResult<BTreeMap<String, Option<String>>> {
    state
        .library
        .run_blocking(|lib| {
            preferences::generics()
                .map(|setting| {
                    Ok((
                        setting.key.to_owned(),
                        setting.visible(lib.setting(setting.key).map_err(err)?),
                    ))
                })
                .collect()
        })
        .await
}

/// Puts every preference back to its default: the reader's appearance and
/// the backup policy too. Credentials stay.
#[tauri::command]
pub async fn settings_reset(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let root = state.backup_root.clone();
    blocking(move || {
        preferences::reset(&app)?;
        BackupPolicy::default().save(&root).map_err(err)
    })
    .await
}

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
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
    blocking(move || Ok(backup_settings_at(root))).await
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
    blocking(move || {
        policy.save(&root).map_err(err)?;
        Ok(backup_settings_at(root))
    })
    .await
}

/// Deletes every backup. The Settings window confirms first.
#[tauri::command]
pub async fn backup_delete_all(state: State<'_, AppState>) -> CmdResult<BackupSettings> {
    let root = state.backup_root.clone();
    blocking(move || {
        delete_all_backups(&root).map_err(err)?;
        Ok(backup_settings_at(root))
    })
    .await
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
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
pub async fn reader_settings_get(state: State<'_, AppState>) -> CmdResult<ReaderSettings> {
    state
        .library
        .run_blocking(|lib| Ok(ReaderSettings::saved(lib)))
        .await
}

#[tauri::command]
pub async fn reader_settings_set(app: AppHandle, settings: ReaderSettings) -> CmdResult<()> {
    blocking(move || preferences::store_reader(&app, &settings, None)).await
}

/// Opens the Settings window, or brings it forward.
pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = WindowLabel::Settings.window(app) {
        window.unminimize()?;
        return window.set_focus();
    }
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    let window = WebviewWindowBuilder::new(
        app,
        WindowLabel::Settings.to_string(),
        WebviewUrl::App("settings.html".into()),
    )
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
