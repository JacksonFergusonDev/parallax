//! Connected Kobos and Kindles: finding them, what's on them, and their upkeep.

use std::path::{Path, PathBuf};

use parallax_core::device_books::{CatalogBook, OnDevice, RemoveOutcome};
use parallax_core::kobo::catalog::device_catalog;
use parallax_core::kobo::connect::{Reconciled, reconcile};
use parallax_core::kobo::upkeep::{History, history};
use parallax_core::settings::{KINDLE_FREE_FROM_PHOTOS, KOBO_FIRMWARE_CHECK, is_on};
use parallax_device::DeviceInfo;
use parallax_device_kobo::{BackupInfo, RestoreOutcome, tidy_apple_double};
use serde::Serialize;
use tauri::ipc::JavaScriptChannelId;
use tauri::{AppHandle, State, Webview};

use crate::blocking::blocking;
use crate::connected::Connected;
use crate::error::{CmdResult, err};
use crate::progress::BookProgress;
use crate::state::AppState;
use crate::{kindle, progress};

/// Log entries the app shows; the full log stays on the device.
const HISTORY_SHOWN: usize = 200;

#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> CmdResult<Vec<DeviceInfo>> {
    let devices = state.devices.clone();
    let free_from_photos = is_on(&state.library.lock(), KINDLE_FREE_FROM_PHOTOS);
    // Removable-media reads can stall. Never perform them on the UI thread.
    blocking(move || Ok(devices.list(free_from_photos))).await
}

/// Everything that happens when a device connects, as Settings say.
#[tauri::command]
pub async fn reconcile_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<Reconciled> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(device) => {
                let done = kindle::reconcile(&devices.kindles, &library, &device)?;
                Ok(Reconciled {
                    reading: done.reading,
                    annotations: done.annotations,
                    ..Reconciled::default()
                })
            }
            Connected::Kobo(kobo) => {
                let mut lib = library.lock();
                reconcile(&mut lib, &kobo, &backups, |_| {}).map_err(err)
            }
        })
    })
    .await
}

/// Ejects the device, once anything using it has finished.
#[tauri::command]
pub async fn eject_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<()> {
    let devices = state.devices.clone();
    blocking(move || {
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => kindle::eject(&devices.kindles, &kindle),
            Connected::Kobo(kobo) => kobo.eject().map_err(err),
        })
    })
    .await
}

/// Library books whose recorded copy is present on the mounted device.
#[tauri::command]
pub async fn books_on_device(
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<Vec<OnDevice>> {
    let library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => {
                kindle::books_on_device(&devices.kindles, &library, &kindle)
            }
            Connected::Kobo(kobo) => {
                let lib = library.lock();
                parallax_core::kobo::catalog::books_on_device(&lib, &kobo).map_err(err)
            }
        })
    })
    .await
}

#[derive(Serialize)]
pub struct KoboBook {
    #[serde(flatten)]
    entry: CatalogBook,
    cover: Option<PathBuf>,
}

/// Imported books and library sends still waiting to be imported.
#[tauri::command]
pub async fn device_books(
    app: AppHandle,
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<serde_json::Value> {
    let cache = kindle::cover_cache(&app)?;
    let library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(device) => {
                let books = kindle::device_books(&devices.kindles, &device, &cache)?;
                serde_json::to_value(books).map_err(err)
            }
            Connected::Kobo(device) => {
                let library = library.lock();
                let db = device.open_db().map_err(err)?;
                let catalog = device_catalog(&library, &device, &db).map_err(err)?;
                drop(library);
                let images = db.image_ids().map_err(err)?;
                let books: Vec<_> = catalog
                    .into_iter()
                    .map(|entry| {
                        let cover = images
                            .get(&entry.book.id)
                            .and_then(|id| device.cache_cover(id, &cache));
                        KoboBook { entry, cover }
                    })
                    .collect();
                serde_json::to_value(books).map_err(err)
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn remove_from_device(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    mount: PathBuf,
    content_ids: Vec<String>,
    expected_serial: Option<String>,
) -> CmdResult<Vec<RemoveOutcome>> {
    let progress = progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        let report = |completed, total, fraction| {
            progress::send(
                progress.as_ref(),
                BookProgress {
                    completed,
                    total,
                    title: None,
                    file_fraction: Some(fraction),
                },
            );
        };
        // Opened in its turn, so the device checked against `expected_serial`
        // is the one changed.
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => {
                if expected_serial.is_some_and(|serial| serial != kindle.serial()) {
                    return Err(
                        "A different Kindle is connected. Confirm the removal again.".into(),
                    );
                }
                Ok(kindle::remove(
                    &library.lock(),
                    &kindle,
                    &content_ids,
                    |completed, total| report(completed, total, 0.0),
                ))
            }
            Connected::Kobo(kobo) => {
                if expected_serial.is_some_and(|serial| serial != kobo.version().serial) {
                    return Err("A different Kobo is connected. Confirm the removal again.".into());
                }
                parallax_core::kobo::catalog::remove_from_device_with_progress(
                    Some(&library.lock()),
                    &kobo,
                    &backups,
                    &content_ids,
                    report,
                )
                .map_err(err)
            }
        })
    })
    .await
}

/// Database backups of a Kobo, newest first.
#[tauri::command]
pub async fn device_backups(
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<Vec<BackupInfo>> {
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || devices.with_kobo(&mount, |kobo| Ok(kobo.backups(&backups)))).await
}

#[tauri::command]
pub async fn device_restore(
    state: State<'_, AppState>,
    mount: PathBuf,
    file: String,
) -> CmdResult<RestoreOutcome> {
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            kobo.restore_backup(&backups, Path::new(&file)).map_err(err)
        })
    })
    .await
}

/// What Parallax's `/.parallax/` records say about the device.
#[tauri::command]
pub async fn device_history(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<History> {
    let devices = state.devices.clone();
    blocking(move || devices.with_kobo(&mount, |kobo| Ok(history(kobo, HISTORY_SHOWN)))).await
}

/// Saves a device report (model, firmware, database layout; no titles,
/// serial or reading data) to `path`. Only reads the device.
#[tauri::command]
pub async fn device_report(
    state: State<'_, AppState>,
    mount: PathBuf,
    path: PathBuf,
) -> CmdResult<()> {
    let devices = state.devices.clone();
    blocking(move || {
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => kindle::report(&devices.kindles, &kindle, &path),
            Connected::Kobo(kobo) => {
                let json = serde_json::to_string_pretty(&kobo.report()).map_err(err)?;
                std::fs::write(&path, json + "\n").map_err(err)
            }
        })
    })
    .await
}

/// "Check this Kobo": mismatches, duplicate collections, leftover covers.
#[tauri::command]
pub async fn kobo_health(
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<parallax_core::kobo::upkeep::Health> {
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::upkeep::health(kobo).map_err(err)
        })
    })
    .await
}

/// Asks Kobo whether newer software is available for this Kobo, when
/// Settings allows it; otherwise answers nothing without asking.
#[tauri::command]
pub async fn kobo_firmware_check(
    state: State<'_, AppState>,
    mount: PathBuf,
) -> CmdResult<Option<parallax_core::kobo::firmware::FirmwareUpdate>> {
    if !is_on(&state.library.lock(), KOBO_FIRMWARE_CHECK) {
        return Ok(None);
    }
    let devices = state.devices.clone();
    blocking(move || {
        // The Kobo is free again while its maker answers.
        let version = devices.with_kobo(&mount, |kobo| Ok(kobo.version().clone()))?;
        parallax_core::kobo::firmware::check_online(&version).map_err(err)
    })
    .await
}

/// Deletes macOS `._*` files from the device; returns how many.
#[tauri::command]
pub async fn tidy_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<usize> {
    let devices = state.devices.clone();
    blocking(move || devices.with_kobo(&mount, |kobo| Ok(tidy_apple_double(kobo)))).await
}

/// Deletes cached covers of books no longer on the device; returns
/// (files, bytes).
#[tauri::command]
pub async fn clean_images(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<(usize, u64)> {
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_device_kobo::remove_orphaned_images(kobo).map_err(err)
        })
    })
    .await
}
