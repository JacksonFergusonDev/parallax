//! Tauri adapter: thin commands over the core crates. No business logic here.

// Tauri commands must take their arguments by value.
#![allow(clippy::needless_pass_by_value)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parallax_convert::Kepubify;
use parallax_convert::amazon::ChildProcess;
use parallax_core::device_books::{CatalogBook, DeviceImportOutcome, OnDevice, RemoveOutcome};
use parallax_core::duplicates::{DeviceGroup, LibraryGroup};
use parallax_core::enhance::{Accepted, DeviceClues, Proposal};
use parallax_core::ingest::{import_archive, import_comic_folder, import_file, is_book_archive};
use parallax_core::kobo::catalog::device_catalog;
use parallax_core::kobo::collections::{CollectionChange, FolderGroup};
use parallax_core::kobo::connect::{Reconciled, reconcile};
use parallax_core::kobo::rules::{PlannedCollection, Trigger};
use parallax_core::kobo::send::{file_sent_books, send_library_books, update_on_device};
use parallax_core::kobo::upkeep::{History, history};
use parallax_core::review::{Review, ToReview, review};
use parallax_core::settings::{AppTheme, KINDLE_FREE_FROM_PHOTOS, KOBO_FIRMWARE_CHECK, is_on};
use parallax_core::transfer::SendOutcome;
use parallax_covers::Candidate;
use parallax_device::{Collection, DeviceInfo};
use parallax_device_kobo::{BackupInfo, KoboDevice, RestoreOutcome, tidy_apple_double};
use parallax_epub::MetadataEdit;
use parallax_library::{
    BookDetail, CUSTOM_COVER_MAX_HEIGHT, CoverQuality, ImportOutcome, Library, ListedBookSummary,
    Rule, Snapshot, SnapshotRestore,
};
use parallax_upscale::{CoreMl, Model};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, JavaScriptChannelId};
use tauri::{AppHandle, Emitter, Manager, State, Webview};
use tauri_plugin_opener::OpenerExt;

mod about;
mod blocking;
mod connected;
#[cfg(feature = "e2e")]
mod e2e;
mod error;
mod highlights;
mod kindle;
mod kindle_email;
mod library_book;
mod menu;
mod preferences;
mod progress;
mod reader;
mod reader_events;
#[cfg(feature = "e2e")]
mod reader_loose_csp;
mod reader_place;
mod search;
mod settings;
mod shared_library;
mod state;
mod theme;
mod updates;
mod upscale;
mod watch;
#[cfg(windows)]
mod win_reader;
mod window_size;
mod windows;

use crate::blocking::blocking;
use crate::connected::Connected;
use crate::error::{CmdResult, err};
use crate::library_book::{LibraryBook, with_cover, with_covers};
use crate::progress::{BookProgress, ImportProgress};
use crate::shared_library::SharedLibrary;
use crate::state::AppState;
use crate::upscale::{Upscaler, find_upscale_models};
use crate::window_size::{WINDOW_STATE_FILE, size_first_window};

/// Event carrying [`ImportProgress`] while series and genres are looked up.
const ENHANCE_PROGRESS: &str = "enhance-progress";
/// Event carrying [`ImportProgress`] while the library is checked.
const CHECK_PROGRESS: &str = "check-progress";
/// Event carrying [`UpscaleProgress`] while a cover is upscaled.
const UPSCALE_PROGRESS: &str = "upscale-progress";

#[derive(Serialize)]
struct CoverInfo {
    width: u32,
    height: u32,
    quality: CoverQuality,
}

#[derive(Clone, Serialize)]
struct UpscaleProgress {
    id: i64,
    detailed: bool,
    done: usize,
    total: usize,
}

/// An upscaled cover waiting to be kept or discarded.
#[derive(Serialize)]
struct UpscalePreview {
    id: i64,
    run: u64,
    before: PathBuf,
    after: PathBuf,
    before_size: (u32, u32),
    after_size: (u32, u32),
}

#[derive(Serialize)]
struct ImportResult {
    path: PathBuf,
    outcome: Result<ImportOutcome, String>,
}

#[tauri::command]
async fn list_devices(state: State<'_, AppState>) -> CmdResult<Vec<DeviceInfo>> {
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

// Off the main thread: a large library takes long enough to read that the
// window would otherwise stop responding.
#[tauri::command(async)]
fn library_list(state: State<AppState>) -> CmdResult<Vec<ListedBookSummary>> {
    state.library.lock().list_summaries().map_err(err)
}

#[tauri::command(async)]
fn library_book_detail(state: State<AppState>, id: i64) -> CmdResult<BookDetail> {
    state.library.lock().book_detail(id).map_err(err)
}

#[tauri::command]
async fn library_import(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
    comic_folder: Option<bool>,
) -> CmdResult<Vec<ImportResult>> {
    let progress = progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    blocking(move || {
        let amazon = ChildProcess::current().map_err(err)?;
        let mut lib = library.lock();
        let total = paths.len();
        let mut outcomes = Vec::new();
        for (index, path) in paths.into_iter().enumerate() {
            progress::report_books(
                progress.as_ref(),
                index,
                total,
                path.file_name().and_then(|n| n.to_str()),
            );
            let outcome = if comic_folder == Some(true) {
                import_comic_folder(&mut lib, &path).map_err(err)
            } else if is_book_archive(&path) {
                outcomes.extend(
                    import_archive(&mut lib, &amazon, &path, |name| {
                        progress::report_books(progress.as_ref(), index, total, Some(name));
                    })
                    .into_iter()
                    .map(|(path, outcome)| ImportResult {
                        path,
                        outcome: outcome.map_err(err),
                    }),
                );
                continue;
            } else {
                import_file(&mut lib, &amazon, &path).map_err(err)
            };
            outcomes.push(ImportResult { path, outcome });
        }
        progress::report_books(progress.as_ref(), total, total, None);
        Ok(outcomes)
    })
    .await
}

#[tauri::command]
fn library_update(state: State<AppState>, id: i64, edit: MetadataEdit) -> CmdResult<LibraryBook> {
    let mut lib = state.library.lock();
    let book = lib.update(id, &edit).map_err(err)?;
    Ok(with_cover(&lib, book))
}

#[tauri::command]
fn library_set_comic_kind(
    state: State<AppState>,
    id: i64,
    kind: parallax_library::Kind,
    direction: parallax_library::Direction,
) -> CmdResult<LibraryBook> {
    let mut lib = state.library.lock();
    let book = lib.set_comic_kind(id, kind, direction).map_err(err)?;
    Ok(with_cover(&lib, book))
}

#[tauri::command]
async fn library_comic_spreads(state: State<'_, AppState>, id: i64) -> CmdResult<usize> {
    state
        .library
        .run_blocking(move |lib| lib.comic_spreads(id).map_err(err))
        .await
}

#[tauri::command]
async fn library_remove(
    app: AppHandle,
    webview: Webview,
    state: State<'_, AppState>,
    ids: Vec<i64>,
    progress: Option<JavaScriptChannelId>,
) -> CmdResult<()> {
    reader::close_windows(&app, Some(&ids));
    let progress = progress.map(|id| id.channel_on(webview));
    state
        .library
        .run_blocking(move |lib| {
            app.state::<reader::OpenBooks>().release(Some(&ids));
            let detail = match ids.as_slice() {
                [id] => lib.book(*id).map_err(err)?.title,
                _ => format!("{} books", ids.len()),
            };
            lib.snapshot("remove", Some(&detail)).map_err(err)?;
            let total = ids.len();
            progress::report_books(progress.as_ref(), 0, total, None);
            for (index, id) in ids.into_iter().enumerate() {
                lib.remove(id).map_err(err)?;
                progress::report_books(progress.as_ref(), index + 1, total, None);
            }
            Ok(())
        })
        .await
}

/// What importing a Goodreads export would change and what needs a decision. Writes nothing.
#[tauri::command]
async fn goodreads_plan(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<parallax_core::goodreads::ImportPlan> {
    state
        .library
        .run_blocking(move |lib| parallax_core::goodreads::plan_file(lib, &path).map_err(err))
        .await
}

/// Saves a Goodreads export with the user's decisions (anything undecided
/// gets the recommended choice). A newer export updates the books saved
/// before by their Goodreads Book Id instead of adding them again.
#[tauri::command]
async fn goodreads_import(
    state: State<'_, AppState>,
    path: PathBuf,
    resolutions: parallax_core::goodreads::Resolutions,
) -> CmdResult<parallax_core::goodreads::ImportReport> {
    state
        .library
        .run_blocking(move |lib| {
            parallax_core::goodreads::import_file(lib, &path, &resolutions).map_err(err)
        })
        .await
}

/// Which library books are on your saved Goodreads shelves, by library id.
#[tauri::command(async)]
fn goodreads_matches(
    state: State<AppState>,
) -> CmdResult<std::collections::HashMap<i64, parallax_core::goodreads::LibraryMatch>> {
    let lib = state.library.lock();
    let saved = parallax_core::goodreads::saved(&lib).map_err(err)?;
    let books = lib.books().map_err(err)?;
    Ok(parallax_core::goodreads::library_matches(&saved, &books))
}

/// Changes a saved Goodreads book here: its status, rating, date read or shelves.
#[tauri::command]
fn goodreads_edit(
    state: State<AppState>,
    goodreads_id: String,
    edit: parallax_core::goodreads::Edit,
) -> CmdResult<parallax_core::goodreads::Book> {
    parallax_core::goodreads::edit_today(&mut state.library.lock(), &goodreads_id, &edit)
        .map_err(err)
}

/// What your saved Goodreads shelves say about your reading, with every book.
#[tauri::command]
async fn goodreads_insights(
    state: State<'_, AppState>,
) -> CmdResult<parallax_core::goodreads_insights::Insights> {
    use parallax_core::goodreads_insights::{insights, today};
    state
        .library
        .run_blocking(|lib| insights(lib, today()).map_err(err))
        .await
}

/// Points the library can go back to, newest first.
#[tauri::command]
fn library_snapshots(state: State<AppState>) -> Vec<Snapshot> {
    state.library.lock().snapshots()
}

#[tauri::command]
async fn library_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> CmdResult<SnapshotRestore> {
    reader::close_windows(&app, None);
    state
        .library
        .run_blocking(move |lib| {
            app.state::<reader::OpenBooks>().release(None);
            lib.restore_snapshot(&file).map_err(err)
        })
        .await
}

/// Database backups of a Kobo, newest first.
#[tauri::command]
async fn device_backups(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<Vec<BackupInfo>> {
    let backups = state.backup_root.clone();
    blocking(move || Ok(KoboDevice::open(&mount).map_err(err)?.backups(&backups))).await
}

#[tauri::command]
async fn device_restore(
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

/// Library books whose recorded copy is present on the mounted device.
#[tauri::command]
async fn books_on_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<Vec<OnDevice>> {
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
struct KoboBook {
    #[serde(flatten)]
    entry: CatalogBook,
    cover: Option<PathBuf>,
}

/// Imported books and library sends still waiting to be imported.
#[tauri::command]
async fn device_books(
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
async fn remove_from_device(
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

#[tauri::command]
async fn update_books(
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

/// Deletes macOS `._*` files from the device; returns how many.
#[tauri::command]
async fn tidy_device(mount: PathBuf) -> CmdResult<usize> {
    blocking(move || {
        KoboDevice::open(&mount)
            .map(|k| tidy_apple_double(&k))
            .map_err(err)
    })
    .await
}

/// Log entries the app shows; the full log stays on the device.
const HISTORY_SHOWN: usize = 200;

/// Saves a device report (model, firmware, database layout; no titles,
/// serial or reading data) to `path`. Only reads the device.
#[tauri::command]
async fn device_report(state: State<'_, AppState>, mount: PathBuf, path: PathBuf) -> CmdResult<()> {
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

/// What Parallax's `/.parallax/` records say about the device.
#[tauri::command]
async fn device_history(mount: PathBuf) -> CmdResult<History> {
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        Ok(history(&kobo, HISTORY_SHOWN))
    })
    .await
}

#[tauri::command]
async fn comic_transfer_estimate(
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
async fn send_books(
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

/// A book's highlights, notes and bookmarks, in reading order.
#[tauri::command]
fn annotations_list(
    state: State<AppState>,
    id: i64,
) -> CmdResult<Vec<parallax_library::Annotation>> {
    state.library.lock().annotations(id).map_err(err)
}

/// Saves a book's annotations as Markdown or JSON at `path` (chosen by the
/// user in a save dialog).
#[tauri::command]
fn annotations_export(
    state: State<AppState>,
    id: i64,
    format: String,
    path: PathBuf,
) -> CmdResult<usize> {
    let lib = state.library.lock();
    let book = lib.book(id).map_err(err)?;
    let items = lib.annotations(id).map_err(err)?;
    let own = lib.parallax_highlights(id).map_err(err)?;
    let text = match format.as_str() {
        "json" => parallax_core::annotations::json(&book, &items, &own),
        _ => parallax_core::annotations::markdown(&book, &items, &own),
    };
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(items.len() + own.len())
}

/// "Check library": every book's cover, metadata and EPUB structure.
#[tauri::command]
async fn library_check(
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

/// "Check this Kobo": mismatches, duplicate collections, leftover covers.
#[tauri::command]
async fn kobo_health(mount: PathBuf) -> CmdResult<parallax_core::kobo::upkeep::Health> {
    blocking(move || {
        parallax_core::kobo::upkeep::health(&KoboDevice::open(&mount).map_err(err)?).map_err(err)
    })
    .await
}

/// Deletes cached covers of books no longer on the device; returns
/// (files, bytes).
#[tauri::command]
async fn clean_images(mount: PathBuf) -> CmdResult<(usize, u64)> {
    blocking(move || {
        parallax_device_kobo::remove_orphaned_images(&KoboDevice::open(&mount).map_err(err)?)
            .map_err(err)
    })
    .await
}

#[tauri::command]
async fn merge_collections(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<usize> {
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        parallax_core::kobo::upkeep::merge_collections(&kobo, &backups).map_err(err)
    })
    .await
}

/// How the Export Library dialog asks for books to be exported.
#[derive(Debug, Deserialize)]
struct ExportRequest {
    /// `true` for one ZIP archive, `false` for a folder.
    archive: bool,
    template: String,
    format: parallax_core::export::BookFormat,
    /// Put your settings in the archive's manifest.
    #[serde(default)]
    settings: bool,
}

/// Exports these books, with their edits and covers, into a ZIP archive or
/// a folder.
#[tauri::command]
async fn library_export(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    ids: Vec<i64>,
    destination: PathBuf,
    request: ExportRequest,
) -> CmdResult<Vec<parallax_core::export::Exported>> {
    use parallax_core::export::{BookFormat, Destination, ExportOptions, export_books};
    let progress = progress.map(|id| id.channel_on(webview));
    state
        .library
        .run_blocking(move |lib| {
            let settings = if request.archive && request.settings {
                Some(parallax_core::settings::exported(lib).map_err(err)?)
            } else {
                None
            };
            let converter = match request.format {
                BookFormat::Kepub => Some(
                    Kepubify::locate()
                        .map_err(err)?
                        .with_options(parallax_core::kobo::send::kepub_options(lib)),
                ),
                BookFormat::Epub => None,
            };
            let destination = if request.archive {
                Destination::Archive(destination)
            } else {
                Destination::Folder(destination)
            };
            let options = ExportOptions {
                template: request.template,
                format: request.format,
                settings,
            };
            let total = ids.len();
            export_books(
                lib,
                &ids,
                &options,
                &destination,
                converter
                    .as_ref()
                    .map(|c| c as &(dyn parallax_convert::Converter + Sync)),
                |index, title| progress::report_books(progress.as_ref(), index, total, Some(title)),
            )
            .map_err(err)
        })
        .await
}

/// How many settings an archive exported from Parallax carries, so the
/// import can offer to use them.
#[tauri::command]
async fn archive_settings(path: PathBuf) -> CmdResult<usize> {
    blocking(move || {
        Ok(parallax_core::export::read_manifest(&path)
            .and_then(|m| m.settings)
            .map_or(0, |s| s.len()))
    })
    .await
}

/// Uses the settings an exported archive carries in place of yours.
#[tauri::command]
async fn archive_use_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<usize> {
    let manifest = blocking(move || Ok(parallax_core::export::read_manifest(&path))).await?;
    let settings = manifest
        .and_then(|m| m.settings)
        .ok_or("This archive has no settings.")?;
    preferences::apply_portable(&app, &state, settings).await
}

/// Asks Kobo whether newer software is available for this Kobo, when
/// Settings allows it; otherwise answers nothing without asking.
#[tauri::command]
async fn kobo_firmware_check(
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

/// Sets the reading layout from Settings on these books.
#[tauri::command]
async fn set_reading_layout(
    state: State<'_, AppState>,
    mount: PathBuf,
    content_ids: Vec<String>,
) -> CmdResult<usize> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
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
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        parallax_core::kobo::layout::apply(&kobo, &backups, &content_ids, &layout).map_err(err)
    })
    .await
}

#[tauri::command]
async fn set_reading_status(
    state: State<'_, AppState>,
    mount: PathBuf,
    content_ids: Vec<String>,
    status: parallax_device::ReadStatus,
    reset_position: bool,
    reset_time: bool,
) -> CmdResult<usize> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::kobo::reading::change_reading_status(
            Some(&lib),
            &kobo,
            &backups,
            &content_ids,
            status,
            reset_position,
            reset_time,
        )
        .map_err(err)
    })
    .await
}

/// What's worth raising about books just added. Holds the library only to
/// list them, not while their files are read.
#[tauri::command]
async fn library_review(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<Review> {
    let library = state.library.clone();
    blocking(move || {
        let added = {
            let lib = library.lock();
            ToReview::read(&lib, &ids).map_err(err)?
        };
        Ok(review(added))
    })
    .await
}

/// Metadata proposals for `ids`, using a connected Kobo's series and
/// folders too when `mount` is given. Holds the library only to read the
/// books, not during lookups.
#[tauri::command]
async fn enhance_propose(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<i64>,
    mount: Option<PathBuf>,
    metron_issue: Option<u64>,
) -> CmdResult<Vec<Proposal>> {
    if metron_issue.is_some() && ids.len() != 1 {
        return Err("Select an issue for one book at a time".into());
    }
    let library = state.library.clone();
    blocking(move || {
        let (books, options, clues, fetch) = {
            let lib = library.lock();
            let books = ids
                .iter()
                .map(|&id| lib.book(id))
                .collect::<parallax_library::Result<Vec<_>>>()
                .map_err(err)?;
            let clues = match mount {
                Some(mount) => {
                    DeviceClues::read(&lib, &KoboDevice::open(&mount).map_err(err)?).map_err(err)?
                }
                None => DeviceClues::default(),
            };
            let fetch = parallax_core::enhance::fetcher(&lib).map_err(err)?;
            let mut options = parallax_core::enhance::options(&lib, &books);
            if let Some(issue) = metron_issue {
                options.select_metron_issue(ids[0], issue);
            }
            (books, options, clues, fetch)
        };
        Ok(parallax_core::enhance::propose(
            &books,
            &options,
            &fetch,
            &clues,
            |index, total, title| {
                if metron_issue.is_some() {
                    return;
                }
                let _ = app.emit(
                    ENHANCE_PROGRESS,
                    ImportProgress {
                        index,
                        total,
                        title: title.to_owned(),
                    },
                );
            },
        ))
    })
    .await
}

/// Saves accepted metadata; returns the updated books.
#[tauri::command]
fn enhance_apply(state: State<AppState>, accepted: Vec<Accepted>) -> CmdResult<Vec<LibraryBook>> {
    let mut lib = state.library.lock();
    let books = parallax_core::enhance::apply(&mut lib, &accepted).map_err(err)?;
    with_covers(&lib, books)
}

/// Puts broken links and cover pages right in these books; returns them.
#[tauri::command]
async fn library_repair(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<Vec<LibraryBook>> {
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
async fn tune_up_start(state: State<'_, AppState>) -> CmdResult<parallax_core::tune_up::Started> {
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
fn tune_up_save(
    state: State<AppState>,
    accepted: Vec<Accepted>,
    snapshot: Option<bool>,
) -> CmdResult<Vec<LibraryBook>> {
    let mut lib = state.library.lock();
    let books = parallax_core::tune_up::save_found(&mut lib, &accepted, snapshot.unwrap_or(false))
        .map_err(err)?;
    with_covers(&lib, books)
}

#[tauri::command]
fn open_metadata_source(app: AppHandle, url: String) -> CmdResult<()> {
    use parallax_metadata::comics::Catalog;

    if ![Catalog::Mangainfo, Catalog::Metron]
        .iter()
        .any(|catalog| catalog.allows_url(&url))
        && url != "https://creativecommons.org/licenses/by-sa/4.0/"
    {
        return Err("Unknown metadata source".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

/// Probable duplicates in the library.
#[tauri::command]
async fn library_duplicates(state: State<'_, AppState>) -> CmdResult<Vec<LibraryGroup>> {
    state
        .library
        .run_blocking(move |lib| parallax_core::duplicates::library_duplicates(lib).map_err(err))
        .await
}

/// Probable duplicates on the device. Only reads it.
#[tauri::command]
async fn device_duplicates(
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
async fn dismiss_duplicates(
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

/// Adds books from the device to the library (all when `content_ids` is
/// `None`). Only reads the device.
#[tauri::command]
async fn import_from_device(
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

#[derive(Serialize)]
struct SavedStats {
    device_serial: String,
    taken_at: String,
    stats: serde_json::Value,
}

/// Reading statistics: read fresh from the Kobo at `mount` (and saved), or
/// the last ones saved when no Kobo is connected. Only reads the device.
#[tauri::command]
async fn reading_stats(
    state: State<'_, AppState>,
    mount: Option<PathBuf>,
) -> CmdResult<Option<SavedStats>> {
    state
        .library
        .run_blocking(move |lib| {
            if let Some(mount) = mount.filter(|m| !kindle::is_kindle(m)) {
                let kobo = KoboDevice::open(&mount).map_err(err)?;
                let stats =
                    parallax_core::kobo::stats::reading_stats(&kobo, Some(lib)).map_err(err)?;
                let json = serde_json::to_string(&stats).map_err(err)?;
                lib.save_reading_stats(&kobo.version().serial, &json)
                    .map_err(err)?;
            }
            let Some((device_serial, taken_at, json)) = lib.latest_reading_stats().map_err(err)?
            else {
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

/// Genre tags and Kobo collections not using standard names (reads only).
/// `mount` adds the connected Kobo's collections.
#[tauri::command]
async fn genres_plan(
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
async fn genres_apply(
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

/// calibre's current library folder, if there is one.
#[tauri::command]
fn calibre_default_library() -> Option<PathBuf> {
    parallax_core::calibre::default_library()
}

/// What importing the calibre library at `path` would do (reads only).
#[tauri::command]
async fn calibre_preview(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<parallax_core::calibre::CalibrePreview> {
    let library = state.library.clone();
    blocking(move || {
        let books = parallax_core::calibre::read_library(&path).map_err(err)?;
        let lib = library.lock();
        Ok(parallax_core::calibre::preview(&lib, &books))
    })
    .await
}

/// Imports the calibre library at `path`; only reads it.
#[tauri::command]
async fn calibre_import(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<Vec<parallax_core::calibre::CalibreImportOutcome>> {
    let progress = progress.map(|id| id.channel_on(webview));
    let library = state.library.clone();
    blocking(move || {
        let books = parallax_core::calibre::read_library(&path).map_err(err)?;
        let amazon = ChildProcess::current().map_err(err)?;
        let mut lib = library.lock();
        let outcomes =
            parallax_core::calibre::import(&mut lib, &amazon, &books, |index, total, title| {
                progress::report_books(progress.as_ref(), index - 1, total, Some(title));
            });
        progress::report_books(progress.as_ref(), outcomes.len(), outcomes.len(), None);
        Ok(outcomes)
    })
    .await
}

#[tauri::command]
async fn list_collections(mount: PathBuf) -> CmdResult<Vec<Collection>> {
    blocking(move || {
        KoboDevice::open(&mount)
            .and_then(|k| k.open_db())
            .and_then(|db| db.collections())
            .map_err(err)
    })
    .await
}

#[tauri::command]
async fn change_collections(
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
async fn folder_groups(mount: PathBuf) -> CmdResult<Vec<FolderGroup>> {
    blocking(move || {
        let books = KoboDevice::open(&mount)
            .and_then(|k| k.open_db())
            .and_then(|db| db.books())
            .map_err(err)?;
        Ok(parallax_core::kobo::collections::folder_groups(&books))
    })
    .await
}

/// Everything that happens when a device connects, as Settings say.
#[tauri::command]
async fn reconcile_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<Reconciled> {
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
fn rules_list(state: State<AppState>) -> CmdResult<Vec<Rule>> {
    state.library.lock().rules().map_err(err)
}

#[tauri::command]
fn rules_save(state: State<AppState>, rule: Rule) -> CmdResult<Rule> {
    state.library.lock().save_rule(&rule).map_err(err)
}

#[tauri::command]
fn rules_delete(state: State<AppState>, id: i64) -> CmdResult<()> {
    state.library.lock().delete_rule(id).map_err(err)
}

/// What enabled rules would add on the device (read-only).
#[tauri::command]
async fn rules_preview(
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
async fn rules_apply(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<usize> {
    let library = state.library.clone();
    let backups = state.backup_root.clone();
    blocking(move || {
        let kobo = KoboDevice::open(&mount).map_err(err)?;
        let lib = library.lock();
        parallax_core::kobo::rules::run(&lib, &kobo, &backups, Trigger::User).map_err(err)
    })
    .await
}

#[tauri::command]
async fn eject_device(state: State<'_, AppState>, mount: PathBuf) -> CmdResult<()> {
    let kindles = state.kindles.clone();
    blocking(move || match Connected::open(&kindles, &mount)? {
        Connected::Kindle(kindle) => kindle::eject(&kindles, &kindle),
        Connected::Kobo(kobo) => kobo.eject().map_err(err),
    })
    .await
}

/// Cover candidates from online providers for a library book.
#[tauri::command]
async fn cover_search(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<Candidate>> {
    let book = state.library.lock().book(id).map_err(err)?;
    let query = parallax_core::covers::query(&book);
    blocking(move || Ok(parallax_covers::search(&query))).await
}

#[tauri::command]
async fn cover_set_url(state: State<'_, AppState>, id: i64, url: String) -> CmdResult<LibraryBook> {
    let library = state.library.clone();
    blocking(move || {
        let image = parallax_covers::download(&url).map_err(err)?;
        let mut lib = library.lock();
        let book = lib.set_cover(id, &image).map_err(err)?;
        Ok(with_cover(&lib, book))
    })
    .await
}

#[tauri::command]
fn cover_set_file(state: State<AppState>, id: i64, path: PathBuf) -> CmdResult<LibraryBook> {
    let image = std::fs::read(&path).map_err(err)?;
    let mut lib = state.library.lock();
    let book = lib.set_cover(id, &image).map_err(err)?;
    Ok(with_cover(&lib, book))
}

#[tauri::command]
fn cover_reset(state: State<AppState>, id: i64) -> CmdResult<LibraryBook> {
    let mut lib = state.library.lock();
    let book = lib.reset_cover(id).map_err(err)?;
    Ok(with_cover(&lib, book))
}

/// Whether this build can upscale covers.
#[tauri::command]
fn cover_upscale_available(state: State<AppState>) -> bool {
    cfg!(target_os = "macos") && state.upscaler.models.is_some()
}

/// The size and rating of the cover sent to devices. Read on demand rather
/// than stored: it takes about a millisecond, and can't go stale.
#[tauri::command]
async fn cover_info(state: State<'_, AppState>, id: i64) -> CmdResult<Option<CoverInfo>> {
    state
        .library
        .run_blocking(move |lib| {
            Ok(lib.cover_size(id).map(|(width, height)| CoverInfo {
                width,
                height,
                quality: CoverQuality::of_height(height),
            }))
        })
        .await
}

/// How many tiles upscaling these books' covers will run, for estimating the
/// time left. Covers that are already full size cost nothing.
#[tauri::command]
async fn cover_upscale_tiles(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<usize> {
    state
        .library
        .run_blocking(move |lib| {
            Ok(ids
                .iter()
                .filter_map(|&id| lib.cover_size(id))
                .filter(|&(_, height)| height < CUSTOM_COVER_MAX_HEIGHT)
                .map(|(width, height)| parallax_upscale::tile_count(width, height))
                .sum())
        })
        .await
}

/// Upscales a book's cover without changing the book. `None` means the cover
/// is already full size. `detailed` picks the slower model, a long job that
/// the UI can cancel with `cover_upscale_cancel_detailed`.
#[tauri::command]
async fn cover_upscale_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    detailed: bool,
) -> CmdResult<Option<UpscalePreview>> {
    let library = state.library.clone();
    let upscaler = state.upscaler.clone();
    let model = if detailed {
        Model::Detailed
    } else {
        Model::Fast
    };
    let cancelled = upscaler.slot(model).token();
    blocking(move || {
        let folder = upscaler
            .models
            .as_ref()
            .ok_or("cover upscaling isn't available")?;
        let cover = library
            .lock()
            .cover_source(id)
            .map_err(err)?
            .ok_or("this book has no cover")?;
        let mut engine = upscaler
            .slot(model)
            .engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cancelled.load(Ordering::Relaxed) {
            return Err(parallax_upscale::Error::Cancelled.to_string());
        }
        if engine.is_none() {
            *engine = Some(CoreMl::load(&folder.join(model.file_name()), model).map_err(err)?);
        }
        let Some(engine) = engine.as_ref() else {
            return Err("cover upscaling isn't available".to_owned());
        };
        let up = parallax_upscale::upscale_cover(
            engine,
            &cover,
            CUSTOM_COVER_MAX_HEIGHT,
            |done, total| {
                let progress = UpscaleProgress {
                    id,
                    detailed,
                    done,
                    total,
                };
                let _ = app.emit(UPSCALE_PROGRESS, progress);
            },
            &cancelled,
        );
        let up = match up {
            Err(parallax_upscale::Error::AlreadyFullSize) => return Ok(None),
            other => other.map_err(err)?,
        };
        let run = upscaler.runs.fetch_add(1, Ordering::Relaxed);
        std::fs::create_dir_all(&upscaler.previews).map_err(err)?;
        let before = upscaler.previews.join(format!("{id}-{run}-before.png"));
        let after = upscaler.after_file(id, run);
        std::fs::write(&before, &up.before_png).map_err(err)?;
        std::fs::write(&after, &up.after_png).map_err(err)?;
        Ok(Some(UpscalePreview {
            id,
            run,
            before,
            after,
            before_size: up.before_size,
            after_size: up.after_size,
        }))
    })
    .await
}

/// Makes a preview the book's cover.
#[tauri::command]
fn cover_upscale_apply(state: State<AppState>, id: i64, run: u64) -> CmdResult<LibraryBook> {
    let image = std::fs::read(state.upscaler.after_file(id, run)).map_err(err)?;
    let mut lib = state.library.lock();
    let book = lib.set_upscaled_cover(id, &image).map_err(err)?;
    Ok(with_cover(&lib, book))
}

/// Stops the running job and discards every undecided preview.
#[tauri::command]
fn cover_upscale_cancel(state: State<AppState>) {
    state.upscaler.fast.cancel();
    state.upscaler.detailed.cancel();
    let _ = std::fs::remove_dir_all(&state.upscaler.previews);
}

/// Stops the detailed job only, leaving the review's queue running.
#[tauri::command]
fn cover_upscale_cancel_detailed(state: State<AppState>) {
    state.upscaler.detailed.cancel();
}

/// The dominant colour of each cover, for sorting by colour; `None` for a
/// cover that can't be read. Only reads covers the app itself stores.
#[tauri::command]
async fn cover_colors(app: AppHandle, paths: Vec<PathBuf>) -> CmdResult<Vec<Option<[u8; 3]>>> {
    let roots = [
        parallax_core::app_data::data_dir()
            .map_err(err)?
            .join("library"),
        app.path()
            .app_cache_dir()
            .map_err(err)?
            .join("device-covers"),
    ]
    .map(|root| root.canonicalize().unwrap_or(root));
    blocking(move || {
        // Anything outside those folders becomes a path that reads as nothing.
        let allowed: Vec<PathBuf> = paths
            .iter()
            .map(|path| {
                path.canonicalize()
                    .ok()
                    .filter(|path| roots.iter().any(|root| path.starts_with(root)))
                    .unwrap_or_default()
            })
            .collect();
        Ok(parallax_library::dominant_colors(&allowed))
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "e2e")]
    e2e::prepare(&mut context);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Move the data before the window state plugin reads its saved layout.
        .plugin(
            tauri::plugin::Builder::<_, ()>::new("parallax-data")
                .setup(|_, _| {
                    parallax_core::app_data::migrate(&parallax_core::app_data::data_dir()?)?;
                    Ok(())
                })
                .build(),
        )
        // Reopens the window where and how big it was last time.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filename(WINDOW_STATE_FILE)
                .with_denylist(&[windows::ABOUT])
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        - tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .setup(|app| {
            let data = parallax_core::app_data::data_dir()?;
            let library = Library::open(data.join("library"))?;
            // tauri.conf.json scopes covers to `$APPDATA`, which doesn't follow
            // PARALLAX_DATA_DIR, so allow the library actually in use.
            app.asset_protocol_scope()
                .allow_directory(data.join("library").join("books"), true)?;
            let previews = app.path().app_cache_dir()?.join("upscale-previews");
            let models = find_upscale_models(app.handle());
            app.manage(AppState {
                library: SharedLibrary::new(library),
                backup_root: data.join("device-backups"),
                upscaler: Arc::new(Upscaler::new(models, previews)),
                kindles: kindle::Shared::default(),
            });
            app.manage(reader::OpenBooks::default());
            // On its own line, so the library is free again before windows change.
            let theme = AppTheme::saved(&app.state::<AppState>().library.lock());
            theme::apply(app.handle(), theme);
            app.manage(menu::MenuState::default());
            app.manage(updates::Pending::default());
            app.set_menu(menu::build(app.handle())?)?;
            app.on_menu_event(menu::on_event);
            #[cfg(feature = "e2e")]
            e2e::start(app);
            size_first_window(app)?;
            updates::start(app.handle());
            watch::start(app.handle())?;
            search::start(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            windows::show_window,
            about::about_info,
            about::about_open_repository,
            list_devices,
            kindle_email::kindle_email_settings,
            kindle_email::kindle_email_settings_set,
            kindle_email::kindle_email_send,
            library_list,
            library_book_detail,
            library_import,
            library_review,
            library_update,
            library_set_comic_kind,
            library_comic_spreads,
            library_remove,
            goodreads_plan,
            goodreads_import,
            goodreads_matches,
            goodreads_edit,
            goodreads_insights,
            library_snapshots,
            library_restore,
            device_backups,
            device_restore,
            books_on_device,
            device_books,
            remove_from_device,
            update_books,
            tidy_device,
            device_history,
            send_books,
            comic_transfer_estimate,
            import_from_device,
            calibre_default_library,
            reading_stats,
            genres_plan,
            genres_apply,
            calibre_preview,
            calibre_import,
            library_duplicates,
            enhance_propose,
            open_metadata_source,
            kobo_health,
            library_check,
            library_repair,
            tune_up_start,
            tune_up_save,
            annotations_list,
            annotations_export,
            highlights::highlights_list,
            highlights::highlights_export,
            highlights::book_highlights,
            device_report,
            clean_images,
            merge_collections,
            set_reading_status,
            set_reading_layout,
            library_export,
            archive_settings,
            archive_use_settings,
            kobo_firmware_check,
            watch::watch_folder_added,
            enhance_apply,
            settings::setting_get,
            settings::setting_set,
            settings::settings_all,
            settings::settings_reset,
            settings::backup_settings,
            settings::backup_settings_set,
            settings::backup_delete_all,
            settings::show_folder,
            settings::reader_settings_get,
            settings::reader_settings_set,
            menu::menu_state,
            updates::update_available,
            updates::update_install,
            updates::update_skip,
            menu::open_help,
            device_duplicates,
            dismiss_duplicates,
            list_collections,
            change_collections,
            folder_groups,
            reconcile_device,
            rules_list,
            rules_save,
            rules_delete,
            rules_preview,
            rules_apply,
            eject_device,
            cover_search,
            cover_set_url,
            cover_set_file,
            cover_reset,
            cover_info,
            cover_upscale_available,
            cover_upscale_tiles,
            cover_upscale_preview,
            cover_upscale_apply,
            cover_upscale_cancel,
            cover_upscale_cancel_detailed,
            cover_colors,
            reader::reader_open,
            reader::reader_book,
            reader::reader_entry,
            reader::reader_save_position,
            reader::reader_save_settings,
            reader::reader_highlights,
            reader::reader_save_highlight,
            reader::reader_delete_highlight,
            reader::reader_define,
            search::search_books,
            search::search_activity,
            search::search_pause,
            search::search_info,
            search::search_set_enabled
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::Focused(true) => menu::focused(window.app_handle(), window.label()),
            tauri::WindowEvent::Destroyed => menu::closed(window.app_handle(), window.label()),
            _ => {}
        })
        .build(context)
        .expect("error while building tauri application");

    #[cfg(target_os = "macos")]
    app.run(|app, event| {
        // The Dock icon brings the library back when only readers are open.
        if let tauri::RunEvent::Reopen { .. } = event {
            let _ = windows::show_library(app);
        }
    });
    #[cfg(not(target_os = "macos"))]
    app.run(|_, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `library_list` itself, asked over IPC: its queries mustn't grow with
    /// the library, as a few for each book did.
    #[test]
    fn listing_the_library_takes_the_same_queries_however_many_books() {
        use std::sync::Arc;

        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
        use tauri::webview::InvokeRequest;
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let run = |books: usize| {
            let dir = tempfile::tempdir().unwrap();
            let library = parallax_library::Library::open(dir.path()).unwrap();
            library.add_placeholder_books(books).unwrap();
            let library = SharedLibrary::new(library);
            let app = mock_builder()
                .manage(AppState {
                    library: library.clone(),
                    backup_root: dir.path().to_path_buf(),
                    upscaler: Arc::new(Upscaler::new(None, dir.path().join("previews"))),
                    kindles: Arc::default(),
                })
                .invoke_handler(tauri::generate_handler![super::library_list])
                .build(tauri::generate_context!(test = true))
                .unwrap();
            let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
                .build()
                .unwrap();
            let count = library.lock().count_queries().unwrap();
            let listed = get_ipc_response(
                &window,
                InvokeRequest {
                    cmd: "library_list".into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: if cfg!(windows) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: InvokeBody::default(),
                    headers: tauri::http::HeaderMap::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            )
            .unwrap()
            .deserialize::<Vec<serde_json::Value>>()
            .unwrap();
            assert_eq!(listed.len(), books);
            count.statements()
        };
        assert_eq!(run(30), run(1));
    }

    #[test]
    fn every_command_is_declared_and_granted_to_its_window() {
        fn names(text: &str, open: &str, close: char) -> Vec<String> {
            let (_, rest) = text.split_once(open).unwrap();
            let (list, _) = rest.split_once(close).unwrap();
            list.split(',')
                .map(|name| name.trim().trim_matches('"'))
                .map(|name| name.rsplit("::").next().unwrap().to_string())
                .filter(|name| !name.is_empty())
                .collect()
        }
        fn granted(capability: &str) -> Vec<String> {
            let capability: serde_json::Value = serde_json::from_str(capability).unwrap();
            let permissions = capability["permissions"].as_array().unwrap();
            permissions
                .iter()
                .map(|p| p.as_str().unwrap().to_string())
                .collect()
        }

        let handled = names(include_str!("lib.rs"), "generate_handler![\n", ']');
        let declared = names(include_str!("../build.rs"), "&[&str] = &[\n", ']');
        assert_eq!(handled, declared, "build.rs differs from generate_handler!");

        let main = granted(include_str!("../capabilities/default.json"));
        let reader = granted(include_str!("../capabilities/reader.json"));
        let about = granted(include_str!("../capabilities/about.json"));
        assert_eq!(
            about,
            [
                "core:event:allow-listen",
                "allow-show-window",
                "allow-about-info",
                "allow-about-open-repository",
            ]
        );
        for command in handled {
            let permission = format!("allow-{}", command.replace('_', "-"));
            let grants = [&main, &reader, &about].map(|scope| scope.contains(&permission));
            let expected = match command.as_str() {
                "show_window" => [true, false, true],
                "about_info" | "about_open_repository" => [false, false, true],
                _ if reader.contains(&permission) => [false, true, false],
                _ => [true, false, false],
            };
            assert_eq!(grants, expected, "unexpected grants for {permission}");
        }
        // The comic viewer uses the same scoped commands for its raster
        // entries and bookmarks. Neither reader can reach other books.
        assert_eq!(
            reader,
            [
                "allow-reader-book",
                "allow-reader-entry",
                "allow-reader-save-position",
                "allow-reader-save-settings",
                "allow-reader-highlights",
                "allow-reader-save-highlight",
                "allow-reader-delete-highlight",
                "allow-reader-define",
            ]
        );
    }

    /// A stub handler, because the real commands run on the Wry runtime. The
    /// ACL it sits behind is the app's own.
    mod acl {
        use std::sync::atomic::{AtomicBool, Ordering};

        use serde_json::Value;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
        use tauri::webview::InvokeRequest;
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        static RAN: AtomicBool = AtomicBool::new(false);

        fn call(label: &str) -> Result<tauri::ipc::InvokeResponseBody, Value> {
            let app = mock_builder()
                .invoke_handler(|invoke| {
                    RAN.store(true, Ordering::SeqCst);
                    invoke.resolver.resolve(());
                    true
                })
                .build(tauri::generate_context!(test = true))
                .unwrap();
            let window = WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap();
            get_ipc_response(
                &window,
                InvokeRequest {
                    cmd: "device_restore".into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: if cfg!(windows) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: InvokeBody::default(),
                    headers: tauri::http::HeaderMap::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            )
        }

        #[test]
        fn only_the_main_window_reaches_device_commands() {
            let refused = call("reader-1").unwrap_err();
            assert!(refused.to_string().contains("not allowed"), "{refused}");
            assert!(!RAN.load(Ordering::SeqCst), "the command ran");

            assert!(call("main").is_ok());
            assert!(RAN.load(Ordering::SeqCst), "the command didn't run");
        }
    }
}
