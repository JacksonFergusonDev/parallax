//! Adding books from files and from calibre.

use std::path::PathBuf;

use parallax_convert::amazon::ChildProcess;
use parallax_core::ingest::{import_archive, import_comic_folder, import_file, is_book_archive};
use parallax_core::review::{Review, ToReview, review};
use parallax_library::ImportOutcome;
use serde::Serialize;
use tauri::ipc::JavaScriptChannelId;
use tauri::{State, Webview};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::progress;
use crate::state::AppState;

#[derive(Serialize)]
pub struct ImportResult {
    path: PathBuf,
    outcome: Result<ImportOutcome, String>,
}

#[tauri::command]
pub async fn library_import(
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

/// What's worth raising about books just added. Holds the library only to
/// list them, not while their files are read.
#[tauri::command]
pub async fn library_review(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<Review> {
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

/// calibre's current library folder, if there is one.
#[tauri::command]
pub fn calibre_default_library() -> Option<PathBuf> {
    parallax_core::calibre::default_library()
}

/// What importing the calibre library at `path` would do (reads only).
#[tauri::command]
pub async fn calibre_preview(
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
pub async fn calibre_import(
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
