//! Checking, repairing and tidying the library.

use std::path::PathBuf;

use parallax_core::duplicates::{DeviceGroup, LibraryGroup};
use parallax_core::enhance::Accepted;
use parallax_device_kobo::KoboDevice;
use tauri::{AppHandle, Emitter, State};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::library_book::{LibraryBook, with_covers};
use crate::progress::ImportProgress;
use crate::state::AppState;

/// Event carrying [`ImportProgress`] while the library is checked.
const CHECK_PROGRESS: &str = "check-progress";

/// "Check library": every book's cover, metadata and EPUB structure.
#[tauri::command]
pub async fn library_check(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Vec<parallax_core::health::Finding>> {
    state
        .library
        .run_blocking(move |lib| {
            parallax_core::health::check_library(lib, |index, total| {
                let _ = app.emit(
                    CHECK_PROGRESS,
                    ImportProgress {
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
    ids: Vec<i64>,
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
/// need no lookup. Reads the books without holding the library.
#[tauri::command]
pub async fn tune_up_start(
    state: State<'_, AppState>,
) -> CmdResult<parallax_core::tune_up::Started> {
    let library = state.library.clone();
    blocking(move || {
        let (books, files) = {
            let lib = library.lock();
            let books = lib.books().map_err(err)?;
            let files: Vec<_> = books.iter().map(|b| lib.book_files(b.id)).collect();
            (books, files)
        };
        let repairable = parallax_core::tune_up::repairable(&books, &files);
        let mut lib = library.lock();
        parallax_core::tune_up::start(&mut lib, &repairable).map_err(err)
    })
    .await
}

/// Saves metadata found while tuning up, under the snapshot it started with
/// (or creates that snapshot when `snapshot` is true).
#[tauri::command]
pub fn tune_up_save(
    state: State<AppState>,
    accepted: Vec<Accepted>,
    snapshot: Option<bool>,
) -> CmdResult<Vec<LibraryBook>> {
    let mut lib = state.library.lock();
    let books = parallax_core::tune_up::save_found(&mut lib, &accepted, snapshot.unwrap_or(false))
        .map_err(err)?;
    with_covers(&lib, books)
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
    mount: PathBuf,
) -> CmdResult<Vec<DeviceGroup>> {
    let library = state.library.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::duplicates::device_duplicates(&lib, &kobo).map_err(err)
    })
    .await
}

/// Remembers that a group isn't duplicates: in the library, or on the
/// device at `mount`.
#[tauri::command]
pub async fn dismiss_duplicates(
    state: State<'_, AppState>,
    key: String,
    mount: Option<PathBuf>,
) -> CmdResult<()> {
    let library = state.library.clone();
    blocking(move || {
        let scope = match mount {
            Some(mount) => parallax_core::duplicates::device_scope(
                &KoboDevice::open(&mount).map_err(err)?.version().serial,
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
    mount: Option<PathBuf>,
) -> CmdResult<parallax_core::genres::TidyPlan> {
    let library = state.library.clone();
    blocking(move || {
        let kobo = mount
            .map(|m| KoboDevice::open(&m))
            .transpose()
            .map_err(err)?;
        let lib = library.lock();
        parallax_core::genres::plan(&lib, kobo.as_ref()).map_err(err)
    })
    .await
}

/// Renames the chosen genre tags and Kobo collections (backed up first).
#[tauri::command]
pub async fn genres_apply(
    state: State<'_, AppState>,
    mount: Option<PathBuf>,
    choice: parallax_core::genres::TidyChoice,
) -> CmdResult<parallax_core::genres::TidyResult> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = mount
            .map(|m| KoboDevice::open(&m))
            .transpose()
            .map_err(err)?;
        let mut lib = library.lock();
        parallax_core::genres::apply_tidy(&mut lib, kobo.as_ref(), &backups, &choice).map_err(err)
    })
    .await
}
