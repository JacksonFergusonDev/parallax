//! Connected Kobos and Kindles: finding them, what's on them, and their upkeep.

use std::path::{Path, PathBuf};

use parallax_core::device_books::{CatalogBook, OnDevice, RemoveOutcome};
use parallax_core::kobo::catalog::device_catalog;
use parallax_core::kobo::connect::{Reconciled, reconcile};
use parallax_core::kobo::upkeep::{History, history};
use parallax_core::settings::{KINDLE_FREE_FROM_PHOTOS, KOBO_FIRMWARE_CHECK, is_on};
use parallax_device::DeviceInfo;
use parallax_device_kobo::{BackupInfo, KoboDevice, RestoreOutcome, tidy_apple_double};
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
    let kindles = state.kindles.clone();
    let free_from_photos = is_on(&state.library.lock(), KINDLE_FREE_FROM_PHOTOS);
    // Removable-media reads can stall. Never perform them on the UI thread.
    blocking(move || {
        let mut devices: Vec<DeviceInfo> = KoboDevice::detect_mounted()
            .iter()
            .map(KoboDevice::info)
            .collect();
        devices.extend(kindle::detect(&kindles, free_from_photos));
        Ok(devices)
    })
    .await
}

/// Everything that happens when a device connects, as Settings say.
#[tauri::command]
pub async fn reconcile_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<Reconciled> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(device) => {
            let done = kindle::reconcile(&kindles, &library, &device)?;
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
    .await
}

#[tauri::command]
pub async fn eject_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<()> {
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => kindle::eject(&kindles, &kindle),
        Connected::Kobo(kobo) => kobo.eject().map_err(err),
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
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => kindle::books_on_device(&kindles, &library, &kindle),
        Connected::Kobo(kobo) => {
            let lib = library.lock();
            parallax_core::kobo::catalog::books_on_device(&lib, &kobo).map_err(err)
        }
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
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(device) => {
            let books = kindle::device_books(&kindles, &device, &cache)?;
            serde_json::to_value(books).map_err(err)
        }
        Connected::Kobo(device) => {
            let library = library.lock();
            let db = device.open_db().map_err(err)?;
            let catalog = device_catalog(&library, &device, &db).map_err(err)?;
            drop(library);
            let images = db.image_ids().map_err(err)?;
            Ok(catalog
                .into_iter()
                .map(|entry| {
                    let cover = images
                        .get(&entry.book.id)
                        .and_then(|id| device.cache_cover(id, &cache));
                    KoboBook { entry, cover }
                })
                .collect::<Vec<_>>())
            .and_then(|books| serde_json::to_value(books).map_err(err))
        }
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
    let kindles = state.kindles.clone();
    blocking(move || {
        // Held before looking at the device, so the one checked against
        // `expected_serial` is the one changed.
        let lib = library.lock();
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
        match Connected::open(&kindles, &mount)? {
            Connected::Kindle(kindle) => {
                if expected_serial.is_some_and(|serial| serial != kindle.serial()) {
                    return Err(
                        "A different Kindle is connected. Confirm the removal again.".into(),
                    );
                }
                Ok(kindle::remove(
                    &lib,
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
                    Some(&lib),
                    &kobo,
                    &backups,
                    &content_ids,
                    report,
                )
                .map_err(err)
            }
        }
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
    blocking(move || Ok(KoboDevice::open(&mount).map_err(err)?.backups(&backups))).await
}

#[tauri::command]
pub async fn device_restore(
    state: State<'_, AppState>,
    mount: PathBuf,
    file: String,
) -> CmdResult<RestoreOutcome> {
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        kobo.restore_backup(&backups, Path::new(&file)).map_err(err)
    })
    .await
}

/// What Parallax's `/.parallax/` records say about the device.
#[tauri::command]
pub async fn device_history(mount: PathBuf) -> CmdResult<History> {
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        Ok(history(&kobo, HISTORY_SHOWN))
    })
    .await
}

/// Saves a device report (model, firmware, database layout; no titles,
/// serial or reading data) to `path`. Only reads the device.
#[tauri::command]
pub async fn device_report(
    state: State<'_, AppState>,
    mount: PathBuf,
    path: PathBuf,
) -> CmdResult<()> {
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => kindle::report(&kindles, &kindle, &path),
        Connected::Kobo(kobo) => {
            let json = serde_json::to_string_pretty(&kobo.report()).map_err(err)?;
            std::fs::write(&path, json + "\n").map_err(err)
        }
    })
    .await
}

/// "Check this Kobo": mismatches, duplicate collections, leftover covers.
#[tauri::command]
pub async fn kobo_health(mount: PathBuf) -> CmdResult<parallax_core::kobo::upkeep::Health> {
    blocking(move || {
        parallax_core::kobo::upkeep::health(&KoboDevice::open(&mount).map_err(err)?).map_err(err)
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
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        parallax_core::kobo::firmware::check_online(kobo.version()).map_err(err)
    })
    .await
}

/// Deletes macOS `._*` files from the device; returns how many.
#[tauri::command]
pub async fn tidy_device(mount: PathBuf) -> CmdResult<usize> {
    blocking(move || {
        KoboDevice::open(&mount)
            .map(|k| tidy_apple_double(&k))
            .map_err(err)
    })
    .await
}

/// Deletes cached covers of books no longer on the device; returns
/// (files, bytes).
#[tauri::command]
pub async fn clean_images(mount: PathBuf) -> CmdResult<(usize, u64)> {
    blocking(move || {
        parallax_device_kobo::remove_orphaned_images(&KoboDevice::open(&mount).map_err(err)?)
            .map_err(err)
    })
    .await
}
