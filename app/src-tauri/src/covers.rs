//! Choosing, fetching and upscaling covers.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use parallax_covers::Candidate;
use parallax_library::{BookId, CUSTOM_COVER_MAX_HEIGHT, CoverImage, CoverQuality};
use parallax_upscale::{CoreMl, Model};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::events::Event;
use crate::library_book::{LibraryBook, with_cover};
use crate::shared_library::SharedLibrary;
use crate::state::AppState;

/// Event carrying [`UpscaleProgress`] while a cover is upscaled.
pub const UPSCALE_PROGRESS: Event<UpscaleProgress> = Event::new("upscale-progress");

/// Makes `image` the book's cover, reading it before taking the library.
fn store(
    library: &SharedLibrary,
    id: BookId,
    image: &[u8],
    upscaled: bool,
) -> CmdResult<LibraryBook> {
    let cover = CoverImage::read(image).map_err(err)?;
    let mut lib = library.lock();
    let book = lib.store_cover(id, &cover, upscaled).map_err(err)?;
    Ok(with_cover(&lib, book))
}

fn cover_size(library: &SharedLibrary, id: BookId) -> Option<(u32, u32)> {
    let files = library.lock().book_files(id);
    files.cover_size()
}

/// Cover candidates from online providers for a library book.
#[tauri::command]
pub async fn cover_search(state: State<'_, AppState>, id: BookId) -> CmdResult<Vec<Candidate>> {
    let library = state.library.clone();
    blocking(move || {
        let book = library.lock().book(id).map_err(err)?;
        let query = parallax_core::covers::query(&book);
        Ok(parallax_covers::search(&query))
    })
    .await
}

#[tauri::command]
pub async fn cover_set_url(
    state: State<'_, AppState>,
    id: BookId,
    url: String,
) -> CmdResult<LibraryBook> {
    let library = state.library.clone();
    blocking(move || {
        let _hold = library.hold_ids();
        let image = parallax_covers::download(&url).map_err(err)?;
        store(&library, id, &image, false)
    })
    .await
}

#[tauri::command]
pub async fn cover_set_file(
    state: State<'_, AppState>,
    id: BookId,
    path: PathBuf,
) -> CmdResult<LibraryBook> {
    let library = state.library.clone();
    blocking(move || {
        let image = std::fs::read(&path).map_err(err)?;
        store(&library, id, &image, false)
    })
    .await
}

#[tauri::command]
pub async fn cover_reset(state: State<'_, AppState>, id: BookId) -> CmdResult<LibraryBook> {
    state
        .library
        .run_blocking(move |lib| {
            let book = lib.reset_cover(id).map_err(err)?;
            Ok(with_cover(lib, book))
        })
        .await
}

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct CoverInfo {
    width: u32,
    height: u32,
    quality: CoverQuality,
}

/// The size and rating of the cover sent to devices. Read on demand rather
/// than stored: it takes about a millisecond, and can't go stale.
#[tauri::command]
pub async fn cover_info(state: State<'_, AppState>, id: BookId) -> CmdResult<Option<CoverInfo>> {
    let library = state.library.clone();
    blocking(move || {
        Ok(cover_size(&library, id).map(|(width, height)| CoverInfo {
            width,
            height,
            quality: CoverQuality::of_height(height),
        }))
    })
    .await
}

/// The dominant colour of each cover, for sorting by colour; `None` for a
/// cover that can't be read. Only reads covers the app itself stores.
#[tauri::command]
pub async fn cover_colors(app: AppHandle, paths: Vec<PathBuf>) -> CmdResult<Vec<Option<[u8; 3]>>> {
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

/// Whether this build can upscale covers.
#[tauri::command]
pub fn cover_upscale_available(state: State<AppState>) -> bool {
    cfg!(target_os = "macos") && state.upscaler.models.is_some()
}

/// How many tiles upscaling these books' covers will run, for estimating the
/// time left. Covers that are already full size cost nothing.
#[tauri::command]
pub async fn cover_upscale_tiles(state: State<'_, AppState>, ids: Vec<BookId>) -> CmdResult<usize> {
    let library = state.library.clone();
    blocking(move || {
        Ok(ids
            .iter()
            .filter_map(|&id| cover_size(&library, id))
            .filter(|&(_, height)| height < CUSTOM_COVER_MAX_HEIGHT)
            .map(|(width, height)| parallax_upscale::tile_count(width, height))
            .sum())
    })
    .await
}

#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct UpscaleProgress {
    id: BookId,
    /// Whether the slower, detailed model is the one running.
    detailed: bool,
    done: usize,
    total: usize,
}

/// An upscaled cover waiting to be kept or discarded.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct UpscalePreview {
    id: BookId,
    run: u64,
    before: PathBuf,
    after: PathBuf,
    before_size: (u32, u32),
    after_size: (u32, u32),
}

/// Upscales a book's cover without changing the book. `None` means the cover
/// is already full size. `detailed` picks the slower model, a long job that
/// the UI can cancel with `cover_upscale_cancel_detailed`.
#[tauri::command]
pub async fn cover_upscale_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    id: BookId,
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
        let source = library.lock().source(id).map_err(err)?;
        let cover = source
            .cover()
            .map_err(err)?
            .ok_or("this book has no cover")?;
        drop(source);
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
                UPSCALE_PROGRESS.emit(&app, &progress);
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
pub async fn cover_upscale_apply(
    state: State<'_, AppState>,
    id: BookId,
    run: u64,
) -> CmdResult<LibraryBook> {
    let library = state.library.clone();
    let preview = state.upscaler.after_file(id, run);
    blocking(move || {
        let image = std::fs::read(preview).map_err(err)?;
        store(&library, id, &image, true)
    })
    .await
}

/// Stops the running job and discards every undecided preview.
#[tauri::command]
pub fn cover_upscale_cancel(state: State<AppState>) {
    state.upscaler.fast.cancel();
    state.upscaler.detailed.cancel();
    let _ = std::fs::remove_dir_all(&state.upscaler.previews);
}

/// Stops the detailed job only, leaving the review's queue running.
#[tauri::command]
pub fn cover_upscale_cancel_detailed(state: State<AppState>) {
    state.upscaler.detailed.cancel();
}
