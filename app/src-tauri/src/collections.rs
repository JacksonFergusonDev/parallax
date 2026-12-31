//! Collections on a Kobo, and the rules that fill them.

use std::path::PathBuf;

use parallax_core::kobo::collections::{CollectionChange, FolderGroup};
use parallax_core::kobo::rules::{PlannedCollection, Trigger};
use parallax_device::Collection;
use parallax_device_kobo::KoboDevice;
use parallax_library::Rule;
use tauri::State;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::state::AppState;

#[tauri::command]
pub async fn list_collections(mount: PathBuf) -> CmdResult<Vec<Collection>> {
    blocking(move || {
        KoboDevice::open(&mount)
            .and_then(|k| k.open_db())
            .and_then(|db| db.collections())
            .map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn change_collections(
    state: State<'_, AppState>,
    mount: PathBuf,
    changes: Vec<CollectionChange>,
) -> CmdResult<()> {
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        parallax_core::kobo::collections::apply(&kobo, &backups, &changes).map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn folder_groups(mount: PathBuf) -> CmdResult<Vec<FolderGroup>> {
    blocking(move || {
        let books = KoboDevice::open(&mount)
            .and_then(|k| k.open_db())
            .and_then(|db| db.books())
            .map_err(err)?;
        Ok(parallax_core::kobo::collections::folder_groups(&books))
    })
    .await
}

#[tauri::command]
pub async fn merge_collections(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<usize> {
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        parallax_core::kobo::upkeep::merge_collections(&kobo, &backups).map_err(err)
    })
    .await
}

#[tauri::command]
pub fn rules_list(state: State<AppState>) -> CmdResult<Vec<Rule>> {
    state.library.lock().rules().map_err(err)
}

#[tauri::command]
pub fn rules_save(state: State<AppState>, rule: Rule) -> CmdResult<Rule> {
    state.library.lock().save_rule(&rule).map_err(err)
}

#[tauri::command]
pub fn rules_delete(state: State<AppState>, id: i64) -> CmdResult<()> {
    state.library.lock().delete_rule(id).map_err(err)
}

/// What enabled rules would add on the device (read-only).
#[tauri::command]
pub async fn rules_preview(
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<Vec<PlannedCollection>> {
    let library = state.library.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::kobo::rules::plan(&lib.rules().map_err(err)?, &lib, &kobo).map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn rules_apply(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<usize> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::kobo::rules::run(&lib, &kobo, &backups, Trigger::User).map_err(err)
    })
    .await
}
