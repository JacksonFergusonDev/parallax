//! Checking, repairing and tidying the library.

use parallax_core::duplicates::{DeviceGroup, LibraryGroup};
use parallax_core::enhance::Accepted;
use parallax_device::DeviceAddress;
use parallax_library::{BookId, LibraryHandle};
use tauri::{AppHandle, State};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::events::Event;
use crate::library_book::{LibraryBook, with_covers};
use crate::progress::ImportProgress;
use crate::state::AppState;

/// Event carrying [`ImportProgress`] while the library is checked.
pub const CHECK_PROGRESS: Event<ImportProgress> = Event::new("check-progress");

/// "Check library": every book's cover, metadata and EPUB structure.
#[tauri::command]
pub async fn library_check(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Vec<parallax_core::health::Finding>> {
    let mut library = state.library.clone();
    blocking(move || {
        parallax_core::health::check_library(&mut library, |index, total| {
            CHECK_PROGRESS.emit(
                &app,
                &ImportProgress {
                    index,
                    total,
                    title: String::new(),
                },
            );
        })
        .map_err(err)
    })
    .await
}

/// Puts broken links and cover pages right in these books; returns them.
#[tauri::command]
pub async fn library_repair(
    state: State<'_, AppState>,
    ids: Vec<BookId>,
) -> CmdResult<Vec<LibraryBook>> {
    state
        .library
        .run_blocking(move |lib| {
            let books = parallax_core::tune_up::repair(lib, &ids).map_err(err)?;
            with_covers(lib, books)
        })
        .await
}

/// Starts tuning up the library: saves a snapshot, then makes the fixes that
/// need no lookup.
#[tauri::command]
pub async fn tune_up_start(
    state: State<'_, AppState>,
) -> CmdResult<parallax_core::tune_up::Started> {
    let mut library = state.library.clone();
    blocking(move || {
        let _hold = library.hold_ids();
        let books = library.lock().books().map_err(err)?;
        let ids: Vec<BookId> = books.iter().map(|b| b.id).collect();
        let repairable = parallax_core::tune_up::repairable(&mut library, &ids).map_err(err)?;
        library
            .with(|lib| parallax_core::tune_up::start(lib, &repairable))
            .map_err(err)
    })
    .await
}

/// Saves metadata found while tuning up, under the snapshot it started with
/// (or creates that snapshot when `snapshot` is true).
#[tauri::command]
pub async fn tune_up_save(
    state: State<'_, AppState>,
    accepted: Vec<Accepted>,
    snapshot: Option<bool>,
) -> CmdResult<Vec<LibraryBook>> {
    state
        .library
        .run_blocking(move |lib| {
            let snapshot = snapshot.unwrap_or(false);
            let books =
                parallax_core::tune_up::save_found(lib, &accepted, snapshot).map_err(err)?;
            with_covers(lib, books)
        })
        .await
}

/// Probable duplicates in the library.
#[tauri::command]
pub async fn library_duplicates(state: State<'_, AppState>) -> CmdResult<Vec<LibraryGroup>> {
    state
        .library
        .run_blocking(move |lib| parallax_core::duplicates::library_duplicates(lib).map_err(err))
        .await
}

/// Probable duplicates on the device. Only reads it.
#[tauri::command]
pub async fn device_duplicates(
    state: State<'_, AppState>,
    mount: DeviceAddress,
) -> CmdResult<Vec<DeviceGroup>> {
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_kobo(&mount, |kobo| {
            parallax_core::duplicates::device_duplicates(&mut library, kobo).map_err(err)
        })
    })
    .await
}

/// Remembers that a group isn't duplicates: in the library, or on the
/// device at `mount`.
#[tauri::command]
pub async fn dismiss_duplicates(
    state: State<'_, AppState>,
    key: String,
    mount: Option<DeviceAddress>,
) -> CmdResult<()> {
    let library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        let scope = match mount {
            Some(mount) => parallax_core::duplicates::device_scope(
                &devices.with_kobo(&mount, |kobo| Ok(kobo.version().serial.clone()))?,
            ),
            None => parallax_core::duplicates::LIBRARY_SCOPE.to_owned(),
        };
        let lib = library.lock();
        lib.dismiss_duplicates(&scope, &key).map_err(err)
    })
    .await
}

/// Genre tags and Kobo collections not using standard names (reads only).
/// `mount` adds the connected Kobo's collections.
#[tauri::command]
pub async fn genres_plan(
    state: State<'_, AppState>,
    mount: Option<DeviceAddress>,
) -> CmdResult<parallax_core::kobo::genres::TidyPlan> {
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_any_kobo(mount.as_ref(), |kobo| {
            parallax_core::kobo::genres::plan(&mut library, kobo).map_err(err)
        })
    })
    .await
}

/// Renames the chosen genre tags and Kobo collections (backed up first).
#[tauri::command]
pub async fn genres_apply(
    state: State<'_, AppState>,
    mount: Option<DeviceAddress>,
    choice: parallax_core::kobo::genres::TidyChoice,
) -> CmdResult<parallax_core::kobo::genres::TidyResult> {
    let mut library = state.library.clone();
    let backups = state.backup_root.clone();
    let devices = state.devices.clone();
    blocking(move || {
        devices.with_any_kobo(mount.as_ref(), |kobo| {
            parallax_core::kobo::genres::apply_tidy(&mut library, kobo, &backups, &choice)
                .map_err(err)
        })
    })
    .await
}
