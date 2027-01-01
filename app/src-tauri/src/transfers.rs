//! Copying books between the library and a device.

use std::path::PathBuf;

use parallax_convert::Kepubify;
use parallax_core::device_books::DeviceImportOutcome;
use parallax_core::kobo::send::{
    file_sent_books, kepub_options, send_library_books, update_on_device,
};
use parallax_core::transfer::{Choose, SendOutcome};
use serde::Serialize;
use tauri::ipc::{Channel, JavaScriptChannelId};
use tauri::{State, Webview};

use crate::blocking::blocking;
use crate::connected::Connected;
use crate::error::{CmdResult, err};
use crate::shared_library::SharedLibrary;
use crate::state::AppState;
use crate::{kindle, progress};

/// The Kobo converter, set up as Settings say.
fn kepubify(library: &SharedLibrary) -> CmdResult<Kepubify> {
    let options = kepub_options(&library.lock());
    Ok(Kepubify::locate().map_err(err)?.with_options(options))
}

#[tauri::command]
pub async fn comic_transfer_estimate(
    state: State<'_, AppState>,
    mount: PathBuf,
    ids: Vec<i64>,
) -> CmdResult<Option<parallax_core::kobo::comics::TransferEstimate>> {
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        // The estimate and its confirmation describe Kobo preparation;
        // comics go to a Kindle without one.
        if kindle::is_kindle(&mount) {
            return Ok(None);
        }
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::comics::estimate(&mut library, kobo, &ids).map_err(err)
        })
    })
    .await
}

/// What sending books did.
#[derive(Serialize)]
pub struct Sent {
    outcomes: Vec<SendOutcome>,
    /// Why the books that were sent couldn't be added to collections. They're
    /// on the device all the same.
    filing_error: Option<String>,
}

#[tauri::command]
pub async fn send_books(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    mount: PathBuf,
    ids: Vec<i64>,
    collection: Option<String>,
) -> CmdResult<Sent> {
    let progress: Option<Channel<parallax_core::transfer::Progress>> =
        progress.map(|id| id.channel_on(webview));
    let mut library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        // Before the wait for the device.
        let books = ids.choose(&mut library);
        devices.with(&mount, |connected| match connected {
            // A Kindle has no collections Parallax can reach, so `collection`
            // and grouping rules don't apply.
            Connected::Kindle(kindle) => {
                let outcomes = kindle::send(&library, &kindle, books, false, progress.as_ref())?;
                Ok(Sent {
                    outcomes,
                    filing_error: None,
                })
            }
            Connected::Kobo(kobo) => {
                let converter = kepubify(&library)?;
                let outcomes =
                    send_library_books(&mut library, &kobo, &converter, books, |event| {
                        progress::send(progress.as_ref(), event);
                    });
                // In the same turn, so nothing else changes the Kobo between.
                let collection = collection.as_deref();
                let filed = file_sent_books(&mut library, &kobo, &backups, &outcomes, collection);
                Ok(Sent {
                    outcomes,
                    filing_error: filed.err().map(err),
                })
            }
        })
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
    let mut library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        // Before the wait for the device.
        let books = ids.choose(&mut library);
        devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => {
                kindle::send(&library, &kindle, books, true, progress.as_ref())
            }
            Connected::Kobo(kobo) => {
                let converter = kepubify(&library)?;
                update_on_device(&mut library, &kobo, &converter, &backups, books, |event| {
                    progress::send(progress.as_ref(), event);
                })
                .map_err(err)
            }
        })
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
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        let report = |index: usize, total, title: &str| {
            progress::report_books(progress.as_ref(), index - 1, total, Some(title));
        };
        let outcomes = devices.with(&mount, |connected| match connected {
            Connected::Kindle(kindle) => kindle::import(
                &devices.kindles,
                &library,
                &kindle,
                content_ids.as_deref(),
                report,
            ),
            Connected::Kobo(kobo) => parallax_core::kobo::import::import_from_device(
                &mut library,
                &kobo,
                content_ids.as_deref(),
                report,
            )
            .map_err(err),
        })?;
        progress::report_books(progress.as_ref(), outcomes.len(), outcomes.len(), None);
        Ok(outcomes)
    })
    .await
}
