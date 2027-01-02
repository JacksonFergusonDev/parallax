//! Looking up metadata and saving what you accept.

use parallax_core::enhance::{Accepted, DeviceClues, Proposal};
use parallax_device::DeviceAddress;
use parallax_library::{BookId, LibraryHandle};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::events::Event;
use crate::library_book::{LibraryBook, with_covers};
use crate::progress::ImportProgress;
use crate::state::AppState;

/// Event carrying [`ImportProgress`] while series and genres are looked up.
pub const ENHANCE_PROGRESS: Event<ImportProgress> = Event::new("enhance-progress");

/// Metadata proposals for `ids`, using a connected Kobo's series and
/// folders too when `mount` is given.
#[tauri::command]
pub async fn enhance_propose(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<BookId>,
    mount: Option<DeviceAddress>,
    metron_issue: Option<u64>,
) -> CmdResult<Vec<Proposal>> {
    if metron_issue.is_some() && ids.len() != 1 {
        return Err("Select an issue for one book at a time".into());
    }
    let mut library = state.library.clone();
    let devices = state.devices.clone();
    blocking(move || {
        let hold = library.hold_ids();
        // The device is free again during the lookups.
        let clues = devices.with_any_kobo(mount.as_ref(), |kobo| match kobo {
            Some(kobo) => DeviceClues::read(&mut library, kobo).map_err(err),
            None => Ok(DeviceClues::default()),
        })?;
        let fetch = parallax_core::enhance::fetcher(&mut library).map_err(err)?;
        let (books, mut options) = library.with(|lib| {
            let books = ids
                .iter()
                .map(|&id| lib.book(id))
                .collect::<parallax_library::Result<Vec<_>>>()
                .map_err(err)?;
            let options = parallax_core::enhance::options(lib, &books);
            CmdResult::Ok((books, options))
        })?;
        // Nor do the lookups need the library: what they find is for you to
        // look over.
        drop(hold);
        if let Some(issue) = metron_issue {
            options.select_metron_issue(ids[0], issue);
        }
        Ok(parallax_core::enhance::propose(
            &books,
            &options,
            &fetch,
            &clues,
            |index, total, title| {
                if metron_issue.is_some() {
                    return;
                }
                ENHANCE_PROGRESS.emit(
                    &app,
                    &ImportProgress {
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
pub async fn enhance_apply(
    state: State<'_, AppState>,
    accepted: Vec<Accepted>,
) -> CmdResult<Vec<LibraryBook>> {
    state
        .library
        .run_blocking(move |lib| {
            let books = parallax_core::enhance::apply(lib, &accepted).map_err(err)?;
            with_covers(lib, books)
        })
        .await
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
