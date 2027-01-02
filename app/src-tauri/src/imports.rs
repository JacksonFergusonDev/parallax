//! Adding books from files and from calibre.

use std::path::PathBuf;

use parallax_convert::amazon::ChildProcess;
use parallax_core::ingest::import_path;
use parallax_core::review::{Review, review};
use parallax_library::{BookId, ImportOutcome, LibraryHandle};
use serde::Serialize;
use tauri::{State, Webview};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::progress;
use crate::progress::{BookProgress, ReportTo};
use crate::state::AppState;

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ImportResult {
    path: PathBuf,
    outcome: Result<ImportOutcome, String>,
}

#[tauri::command]
pub async fn library_import(
    webview: Webview,
    progress: ReportTo<BookProgress>,
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
    comic_folder: Option<bool>,
) -> CmdResult<Vec<ImportResult>> {
    let progress = progress.open(webview);
    let comic_folder = comic_folder == Some(true);
    let mut library = state.library.clone();
    blocking(move || {
        let amazon = ChildProcess::current().map_err(err)?;
        let total = paths.len();
        let mut outcomes = Vec::new();
        for (index, path) in paths.into_iter().enumerate() {
            progress::report_books(
                progress.as_ref(),
                index,
                total,
                path.file_name().and_then(|n| n.to_str()),
            );
            let added = import_path(&mut library, &amazon, &path, comic_folder, |name| {
                progress::report_books(progress.as_ref(), index, total, Some(name));
            });
            outcomes.extend(added.into_iter().map(|(path, outcome)| ImportResult {
                path,
                outcome: outcome.map_err(err),
            }));
        }
        progress::report_books(progress.as_ref(), total, total, None);
        Ok(outcomes)
    })
    .await
}

/// What's worth raising about books just added.
#[tauri::command]
pub async fn library_review(state: State<'_, AppState>, ids: Vec<BookId>) -> CmdResult<Review> {
    let mut library = state.library.clone();
    blocking(move || review(&mut library, &ids).map_err(err)).await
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
    let mut library = state.library.clone();
    blocking(move || {
        let books = parallax_core::calibre::read_library(&path).map_err(err)?;
        Ok(library.with(|lib| parallax_core::calibre::preview(lib, &books)))
    })
    .await
}

/// Imports the calibre library at `path`; only reads it.
#[tauri::command]
pub async fn calibre_import(
    webview: Webview,
    progress: ReportTo<BookProgress>,
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<Vec<parallax_core::calibre::CalibreImportOutcome>> {
    let progress = progress.open(webview);
    let mut library = state.library.clone();
    blocking(move || {
        let books = parallax_core::calibre::read_library(&path).map_err(err)?;
        let amazon = ChildProcess::current().map_err(err)?;
        let outcomes =
            parallax_core::calibre::import(&mut library, &amazon, &books, |index, total, title| {
                progress::report_books(progress.as_ref(), index - 1, total, Some(title));
            });
        progress::report_books(progress.as_ref(), outcomes.len(), outcomes.len(), None);
        Ok(outcomes)
    })
    .await
}
