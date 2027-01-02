//! Reading statistics, and how books on a Kobo are marked and laid out.

use parallax_device::{ContentId, DeviceAddress, DeviceSerial};
use parallax_device_kobo::Resets;
use parallax_library::Timestamp;
use serde::Serialize;
use tauri::State;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::kindle;
use crate::state::AppState;

/// What's saved, and so what [`SavedStats::stats`] holds.
type Stats = parallax_core::kobo::stats::ReadingStats;

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct SavedStats {
    device_serial: DeviceSerial,
    taken_at: Timestamp,
    /// As saved, so stats from an older version lack what was added since.
    #[cfg_attr(test, specta(type = Stats))]
    stats: serde_json::Value,
}

/// Reading statistics: read fresh from the Kobo at `mount` (and saved), or
/// the last ones saved when no Kobo is connected. Only reads the device.
#[tauri::command]
pub async fn reading_stats(
    state: State<'_, AppState>,
    mount: Option<DeviceAddress>,
) -> CmdResult<Option<SavedStats>> {
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        if let Some(mount) = mount.filter(|m| !kindle::is_kindle(m)) {
            devices.with_kobo(&mount, |kobo| {
                let stats: Stats =
                    parallax_core::kobo::stats::reading_stats(kobo, Some(&mut library))
                        .map_err(err)?;
                let json = serde_json::to_string(&stats).map_err(err)?;
                library
                    .lock()
                    .save_reading_stats(&kobo.version().serial, &json)
                    .map_err(err)
            })?;
        }
        let latest = library.lock().latest_reading_stats().map_err(err)?;
        let Some((device_serial, taken_at, json)) = latest else {
            return Ok(None);
        };
        Ok(Some(SavedStats {
            device_serial,
            taken_at,
            stats: serde_json::from_str(&json).map_err(err)?,
        }))
    })
    .await
}

#[tauri::command]
pub async fn set_reading_status(
    state: State<'_, AppState>,
    mount: DeviceAddress,
    content_ids: Vec<ContentId>,
    status: parallax_device::ReadStatus,
    reset_position: bool,
    reset_time: bool,
) -> CmdResult<usize> {
    let mut library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    let resets = Resets {
        position: reset_position,
        time: reset_time,
    };
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::reading::change_reading_status(
                Some(&mut library),
                kobo,
                &backups,
                &content_ids,
                status,
                resets,
            )
            .map_err(err)
        })
    })
    .await
}

/// Sets the reading layout from Settings on these books.
#[tauri::command]
pub async fn set_reading_layout(
    state: State<'_, AppState>,
    mount: DeviceAddress,
    content_ids: Vec<ContentId>,
) -> CmdResult<usize> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        let layout = {
            let lib = library.lock();
            parallax_core::kobo::layout::saved_layout(&lib)
        };
        if layout.is_empty() {
            return Err(
                "Choose a font or layout in Settings › Kobo › Reading layout first.".to_owned(),
            );
        }
        devices.with_kobo(&mount, |kobo| {
            parallax_core::kobo::layout::apply(kobo, &backups, &content_ids, &layout).map_err(err)
        })
    })
    .await
}
