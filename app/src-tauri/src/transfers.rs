//! Copying books between the library and a device.

use std::path::PathBuf;

use parallax_convert::Kepubify;
use parallax_core::device_books::DeviceImportOutcome;
use parallax_core::kobo::send::{file_sent_books, send_library_books, update_on_device};
use parallax_core::transfer::SendOutcome;
use parallax_device_kobo::KoboDevice;
use tauri::ipc::{Channel, JavaScriptChannelId};
use tauri::{State, Webview};

use crate::blocking::blocking;
use crate::connected::Connected;
use crate::error::{CmdResult, err};
use crate::state::AppState;
use crate::{kindle, progress};

#[tauri::command]
pub async fn comic_transfer_estimate(
    state: State<'_, AppState>,
    mount: PathBuf,
    ids: Vec<i64>,
) -> CmdResult<Option<parallax_core::kobo::comics::TransferEstimate>> {
    let library = state.library.clone();
    blocking(move || {
        // The estimate and its confirmation describe Kobo preparation;
        // comics go to a Kindle without one.
        if kindle::is_kindle(&mount) {
            return Ok(None);
        }
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::kobo::comics::estimate(&lib, &kobo, &ids).map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn send_books(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    mount: PathBuf,
    ids: Vec<i64>,
    collection: Option<String>,
) -> CmdResult<Vec<SendOutcome>> {
    let progress: Option<Channel<parallax_core::transfer::Progress>> =
        progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let kindles = state.kindles.clone();
    blocking(move || {
        match Connected::open(&kindles, &mount)? {
            // A Kindle has no collections Parallax can reach, so `collection`
            // and grouping rules don't apply.
            Connected::Kindle(kindle) => {
                kindle::send(&library, &kindle, &ids, false, progress.as_ref())
            }
            Connected::Kobo(kobo) => {
                let lib = library.lock();
                let converter = Kepubify::locate()
                    .map_err(err)?
                    .with_options(parallax_core::kobo::send::kepub_options(&lib));
                let outcomes = send_library_books(&lib, &kobo, &converter, &ids, |event| {
                    progress::send(progress.as_ref(), event);
                });
                file_sent_books(&lib, &kobo, &backups, &outcomes, collection.as_deref())
                    .map_err(err)?;
                Ok(outcomes)
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn update_books(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    mount: PathBuf,
    ids: Vec<i64>,
) -> CmdResult<Vec<SendOutcome>> {
    let progress: Option<Channel<parallax_core::transfer::Progress>> =
        progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => kindle::send(&library, &kindle, &ids, true, progress.as_ref()),
        Connected::Kobo(kobo) => {
            let lib = library.lock();
            let converter = Kepubify::locate()
                .map_err(err)?
                .with_options(parallax_core::kobo::send::kepub_options(&lib));
            update_on_device(&lib, &kobo, &converter, &backups, &ids, |event| {
                progress::send(progress.as_ref(), event);
            })
            .map_err(err)
        }
    })
    .await
}

/// Adds books from the device to the library (all when `content_ids` is
/// `None`). Only reads the device.
#[tauri::command]
pub async fn import_from_device(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    mount: PathBuf,
    content_ids: Option<Vec<String>>,
) -> CmdResult<Vec<DeviceImportOutcome>> {
    let progress = progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => {
            let outcomes = kindle::import(
                &kindles,
                &library,
                &kindle,
                content_ids.as_deref(),
                |index, total, title| {
                    progress::report_books(progress.as_ref(), index - 1, total, Some(title));
                },
            )?;
            progress::report_books(progress.as_ref(), outcomes.len(), outcomes.len(), None);
            Ok(outcomes)
        }
        Connected::Kobo(kobo) => {
            let mut lib = library.lock();
            let outcomes = parallax_core::kobo::import::import_from_device(
                &mut lib,
                &kobo,
                content_ids.as_deref(),
                |index, total, title| {
                    progress::report_books(progress.as_ref(), index - 1, total, Some(title));
                },
            )
            .map_err(err)?;
            progress::report_books(progress.as_ref(), outcomes.len(), outcomes.len(), None);
            Ok(outcomes)
        }
    })
    .await
}
