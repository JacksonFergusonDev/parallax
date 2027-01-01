//! Collections on a Kobo, and the rules that fill them.

use parallax_core::kobo::collections::{CollectionChange, FolderGroup};
use parallax_core::kobo::rules::{PlannedCollection, Trigger};
use parallax_device::{Collection, DeviceAddress};
use parallax_library::{Rule, RuleDraft, RuleId};
use tauri::State;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::state::AppState;

#[tauri::command]
pub async fn list_collections(
    state: State<'_, AppState>,
    mount: DeviceAddress,
) -> CmdResult<Vec<Collection>> {
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            kobo.open_db().and_then(|db| db.collections()).map_err(err)
        })
    })
    .await
}

#[tauri::command]
pub async fn change_collections(
    state: State<'_, AppState>,
    mount: DeviceAddress,
    changes: Vec<CollectionChange>,
) -> CmdResult<()> {
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::collections::apply(kobo, &backups, &changes).map_err(err)
        })
    })
    .await
}

#[tauri::command]
pub async fn folder_groups(
    state: State<'_, AppState>,
    mount: DeviceAddress,
) -> CmdResult<Vec<FolderGroup>> {
    let devices = state.devices.clone();
    blocking(move || {
        let books = devices.with_kobo(&mount, |kobo| {
            kobo.open_db().and_then(|db| db.books()).map_err(err)
        })?;
        Ok(parallax_core::kobo::collections::folder_groups(&books))
    })
    .await
}

#[tauri::command]
pub async fn merge_collections(
    state: State<'_, AppState>,
    mount: DeviceAddress,
) -> CmdResult<usize> {
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::upkeep::merge_collections(kobo, &backups).map_err(err)
        })
    })
    .await
}

#[tauri::command]
pub async fn rules_list(state: State<'_, AppState>) -> CmdResult<Vec<Rule>> {
    state
        .library
        .run_blocking(|lib| lib.rules().map_err(err))
        .await
}

/// Adds a rule, or with `id` changes that one.
#[tauri::command]
pub async fn rules_save(
    state: State<'_, AppState>,
    id: Option<RuleId>,
    rule: RuleDraft,
) -> CmdResult<Rule> {
    state
        .library
        .run_blocking(move |lib| lib.save_rule(id, &rule).map_err(err))
        .await
}

#[tauri::command]
pub async fn rules_delete(state: State<'_, AppState>, id: RuleId) -> CmdResult<()> {
    state
        .library
        .run_blocking(move |lib| lib.delete_rule(id).map_err(err))
        .await
}

/// What enabled rules would add on the device (read-only).
#[tauri::command]
pub async fn rules_preview(
    state: State<'_, AppState>,
    mount: DeviceAddress,
) -> CmdResult<Vec<PlannedCollection>> {
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            let rules = library.lock().rules().map_err(err)?;
            parallax_core::kobo::rules::plan(&rules, &mut library, kobo).map_err(err)
        })
    })
    .await
}

#[tauri::command]
pub async fn rules_apply(state: State<'_, AppState>, mount: DeviceAddress) -> CmdResult<usize> {
    let mut library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::rules::run(&mut library, kobo, &backups, Trigger::User)
                .map_err(err)
        })
    })
    .await
}
