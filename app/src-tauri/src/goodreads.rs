//! Your Goodreads export, saved with the library.

use std::path::PathBuf;

use parallax_library::BookId;
use tauri::State;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::state::AppState;

/// What importing a Goodreads export would change and what needs a decision. Writes nothing.
#[tauri::command]
pub async fn goodreads_plan(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CmdResult<parallax_core::goodreads::ImportPlan> {
    let mut library = state.library.clone();
    blocking(move || parallax_core::goodreads::plan_file(&mut library, &path).map_err(err)).await
}

/// Saves a Goodreads export with the user's decisions (anything undecided
/// gets the recommended choice). A newer export updates the books saved
/// before by their Goodreads Book Id instead of adding them again.
#[tauri::command]
pub async fn goodreads_import(
    state: State<'_, AppState>,
    path: PathBuf,
    resolutions: parallax_core::goodreads::Resolutions,
) -> CmdResult<parallax_core::goodreads::ImportReport> {
    let mut library = state.library.clone();
    blocking(move || {
        parallax_core::goodreads::import_file(&mut library, &path, &resolutions).map_err(err)
    })
    .await
}

/// Which library books are on your saved Goodreads shelves, by library id.
#[tauri::command]
pub async fn goodreads_matches(
    state: State<'_, AppState>,
) -> CmdResult<std::collections::HashMap<BookId, parallax_core::goodreads::LibraryMatch>> {
    let library = state.library.clone();
    blocking(move || {
        let (saved, books) = {
            let lib = library.lock();
            let saved = parallax_core::goodreads::saved(&lib).map_err(err)?;
            (saved, lib.books().map_err(err)?)
        };
        Ok(parallax_core::goodreads::library_matches(&saved, &books))
    })
    .await
}

/// Changes a saved Goodreads book here: its status, rating, date read or shelves.
#[tauri::command]
pub async fn goodreads_edit(
    state: State<'_, AppState>,
    goodreads_id: String,
    edit: parallax_core::goodreads::Edit,
) -> CmdResult<parallax_core::goodreads::Book> {
    state
        .library
        .run_blocking(move |lib| {
            parallax_core::goodreads::edit_today(lib, &goodreads_id, &edit).map_err(err)
        })
        .await
}

/// What your saved Goodreads shelves say about your reading, with every book.
#[tauri::command]
pub async fn goodreads_insights(
    state: State<'_, AppState>,
) -> CmdResult<parallax_core::goodreads_insights::Insights> {
    use parallax_core::goodreads_insights::{insights, today};
    state
        .library
        .run_blocking(|lib| insights(lib, today()).map_err(err))
        .await
}
