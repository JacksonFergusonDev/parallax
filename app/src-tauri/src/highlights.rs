//! Every highlight in the library, for the main window.

use std::collections::HashSet;
use std::path::PathBuf;

use parallax_core::highlights::{Exported, Format};
use parallax_library::{Highlight, ReaderHighlight};
use serde::Serialize;
use tauri::State;

use crate::{AppState, CmdResult, err};

/// A highlight with its key, which only this window gets: written out, it
/// would give away the device's serial number.
#[derive(Serialize)]
pub struct Listed {
    key: String,
    #[serde(flatten)]
    highlight: Highlight,
}

/// Every highlight and note, from devices and Parallax.
#[tauri::command]
pub async fn highlights_list(state: State<'_, AppState>) -> CmdResult<Vec<Listed>> {
    let library = state.library.clone();
    tauri::async_runtime::spawn_blocking(move || {
        library
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .highlights()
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
    .map_err(err)?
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
    tauri::async_runtime::spawn_blocking(move || {
        // Held only while collecting: the folder may be on a slow drive.
        let job = {
            let lib = library
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    .map_err(err)?
}

/// One book's highlights made in Parallax.
#[tauri::command]
pub fn book_highlights(state: State<AppState>, id: i64) -> CmdResult<Vec<ReaderHighlight>> {
    state.library().parallax_highlights(id).map_err(err)
}
