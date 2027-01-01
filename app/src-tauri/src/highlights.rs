//! Highlights and notes, for the main window: every one in the library, and
//! one book's.

use std::collections::HashSet;
use std::path::PathBuf;

use parallax_core::highlights::{Exported, Format};
use parallax_library::{Highlight, ReaderHighlight};
use serde::Serialize;
use tauri::State;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::state::AppState;

/// A highlight with its key, which only this window gets: written out, it
/// would give away the device's serial number.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct Listed {
    /// Stable while the highlight is.
    key: String,
    #[serde(flatten)]
    highlight: Highlight,
}

/// Every highlight and note, from devices and Parallax.
#[tauri::command]
pub async fn highlights_list(state: State<'_, AppState>) -> CmdResult<Vec<Listed>> {
    state
        .library
        .run_blocking(|lib| {
            lib.highlights()
                .map(|items| {
                    items
                        .into_iter()
                        .map(|highlight| Listed {
                            key: highlight.key.clone(),
                            highlight,
                        })
                        .collect()
                })
                .map_err(err)
        })
        .await
}

/// Saves the highlights named by `keys`, or all of them, at `path` (chosen by
/// the user in a dialog).
#[tauri::command]
pub async fn highlights_export(
    state: State<'_, AppState>,
    format: Format,
    path: PathBuf,
    keys: Option<Vec<String>>,
) -> CmdResult<Exported> {
    let library = state.library.clone();
    blocking(move || {
        // Held only while collecting: the folder may be on a slow drive.
        let job = {
            let lib = library.lock();
            let mut items = lib.highlights().map_err(err)?;
            if let Some(keys) = keys {
                let keys: HashSet<String> = keys.into_iter().collect();
                items.retain(|h| keys.contains(&h.key));
            }
            parallax_core::highlights::prepare(&lib, items, format).map_err(err)?
        };
        job.write(&path).map_err(err)
    })
    .await
}

/// One book's highlights made in Parallax.
#[tauri::command]
pub async fn book_highlights(
    state: State<'_, AppState>,
    id: i64,
) -> CmdResult<Vec<ReaderHighlight>> {
    state
        .library
        .run_blocking(move |lib| lib.parallax_highlights(id).map_err(err))
        .await
}

/// A book's highlights, notes and bookmarks, in reading order.
#[tauri::command]
pub async fn annotations_list(
    state: State<'_, AppState>,
    id: i64,
) -> CmdResult<Vec<parallax_library::Annotation>> {
    state
        .library
        .run_blocking(move |lib| lib.annotations(id).map_err(err))
        .await
}

/// Saves a book's annotations as Markdown or JSON at `path` (chosen by the
/// user in a save dialog).
#[tauri::command]
pub async fn annotations_export(
    state: State<'_, AppState>,
    id: i64,
    format: String,
    path: PathBuf,
) -> CmdResult<usize> {
    let (book, items, own) = state
        .library
        .run_blocking(move |lib| {
            Ok((
                lib.book(id).map_err(err)?,
                lib.annotations(id).map_err(err)?,
                lib.parallax_highlights(id).map_err(err)?,
            ))
        })
        .await?;
    blocking(move || {
        let text = match format.as_str() {
            "json" => parallax_core::annotations::json(&book, &items, &own),
            _ => parallax_core::annotations::markdown(&book, &items, &own),
        };
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(items.len() + own.len())
    })
    .await
}
