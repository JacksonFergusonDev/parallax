//! Exporting the library, and the settings an export carries.

use std::path::PathBuf;

use parallax_convert::Kepubify;
use parallax_library::{BookId, LibraryHandle};
use serde::Deserialize;
use tauri::{AppHandle, State, Webview};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::progress::{BookProgress, ReportTo};
use crate::state::AppState;
use crate::{preferences, progress};

/// How the Export Library dialog asks for books to be exported.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ExportRequest {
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
pub async fn library_export(
    webview: Webview,
    progress: ReportTo<BookProgress>,
    state: State<'_, AppState>,
    ids: Vec<BookId>,
    destination: PathBuf,
    request: ExportRequest,
) -> CmdResult<Vec<parallax_core::export::Exported>> {
    use parallax_core::export::{BookFormat, Destination, ExportOptions, export_books};
    let progress = progress.open(webview);
    let mut library = state.library.clone();
    blocking(move || {
        let settings = if request.archive && request.settings {
            Some(
                library
                    .with(|lib| parallax_core::settings::exported(lib))
                    .map_err(err)?,
            )
        } else {
            None
        };
        let converter = match request.format {
            BookFormat::Kepub => {
                let options = library.with(|lib| parallax_core::kobo::send::kepub_options(lib));
                Some(Kepubify::locate().map_err(err)?.with_options(options))
            }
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
            &mut library,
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
pub async fn archive_settings(path: PathBuf) -> CmdResult<usize> {
    blocking(move || {
        Ok(parallax_core::export::read_manifest(&path)
            .and_then(|m| m.settings)
            .map_or(0, |s| s.len()))
    })
    .await
}

/// Uses the settings an exported archive carries in place of yours.
#[tauri::command]
pub async fn archive_use_settings(app: AppHandle, path: PathBuf) -> CmdResult<usize> {
    let manifest = blocking(move || Ok(parallax_core::export::read_manifest(&path))).await?;
    let settings = manifest
        .and_then(|m| m.settings)
        .ok_or("This archive has no settings.")?;
    blocking(move || Ok(preferences::apply_portable(&app, settings))).await
}
