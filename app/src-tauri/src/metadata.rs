//! Looking up metadata and saving what you accept.

use std::path::PathBuf;

use parallax_core::enhance::{Accepted, DeviceClues, Proposal};
use parallax_device_kobo::KoboDevice;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::library_book::{LibraryBook, with_covers};
use crate::progress::ImportProgress;
use crate::state::AppState;

/// Event carrying [`ImportProgress`] while series and genres are looked up.
const ENHANCE_PROGRESS: &str = "enhance-progress";

/// Metadata proposals for `ids`, using a connected Kobo's series and
/// folders too when `mount` is given. Holds the library only to read the
/// books, not during lookups.
#[tauri::command]
pub async fn enhance_propose(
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
pub fn enhance_apply(
    state: State<AppState>,
    accepted: Vec<Accepted>,
) -> CmdResult<Vec<LibraryBook>> {
    let mut lib = state.library.lock();
    let books = parallax_core::enhance::apply(&mut lib, &accepted).map_err(err)?;
    with_covers(&lib, books)
}

#[tauri::command]
pub fn open_metadata_source(app: AppHandle, url: String) -> CmdResult<()> {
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
