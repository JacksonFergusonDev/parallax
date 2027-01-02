//! Your library's books: listing, editing, removing and going back to a snapshot.

use parallax_epub::MetadataEdit;
use parallax_library::{
    BookDetail, BookId, ListedBookSummary, Snapshot, SnapshotOp, SnapshotRestore,
};
use tauri::{AppHandle, Manager, State, Webview};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::library_book::{LibraryBook, with_cover};
use crate::progress::{BookProgress, ReportTo};
use crate::state::AppState;
use crate::{progress, reader};

#[tauri::command]
pub async fn library_list(state: State<'_, AppState>) -> CmdResult<Vec<ListedBookSummary>> {
    state
        .library
        .run_blocking(|lib| lib.list_summaries().map_err(err))
        .await
}

#[tauri::command]
pub async fn library_book_detail(state: State<'_, AppState>, id: BookId) -> CmdResult<BookDetail> {
    state
        .library
        .run_blocking(move |lib| lib.book_detail(id).map_err(err))
        .await
}

#[tauri::command]
pub async fn library_update(
    state: State<'_, AppState>,
    id: BookId,
    edit: MetadataEdit,
) -> CmdResult<LibraryBook> {
    state
        .library
        .run_blocking(move |lib| {
            let book = lib.update(id, &edit).map_err(err)?;
            Ok(with_cover(lib, book))
        })
        .await
}

#[tauri::command]
pub async fn library_set_comic_kind(
    state: State<'_, AppState>,
    id: BookId,
    kind: parallax_library::Kind,
    direction: parallax_library::Direction,
) -> CmdResult<LibraryBook> {
    state
        .library
        .run_blocking(move |lib| {
            let book = lib.set_comic_kind(id, kind, direction).map_err(err)?;
            Ok(with_cover(lib, book))
        })
        .await
}

#[tauri::command]
pub async fn library_comic_spreads(state: State<'_, AppState>, id: BookId) -> CmdResult<usize> {
    let library = state.library.clone();
    blocking(move || {
        let source = library.lock().source(id).map_err(err)?;
        source.comic_spreads().map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn library_remove(
    app: AppHandle,
    webview: Webview,
    state: State<'_, AppState>,
    ids: Vec<BookId>,
    progress: ReportTo<BookProgress>,
) -> CmdResult<()> {
    reader::close_windows(&app, Some(&ids));
    let progress = progress.open(webview);
    let library = state.library.clone();
    blocking(move || {
        let mut lib = library.lock_unread(Some(&ids));
        // Again, for any opened during the wait.
        reader::close_windows(&app, Some(&ids));
        app.state::<reader::OpenBooks>().release(Some(&ids));
        let detail = match ids.as_slice() {
            [id] => lib.book(*id).map_err(err)?.title,
            _ => format!("{} books", ids.len()),
        };
        lib.snapshot(SnapshotOp::Remove, Some(&detail))
            .map_err(err)?;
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

/// Points the library can go back to, newest first.
#[tauri::command]
pub async fn library_snapshots(state: State<'_, AppState>) -> CmdResult<Vec<Snapshot>> {
    let library = state.library.clone();
    blocking(move || {
        let root = library.lock().root().to_owned();
        Ok(parallax_library::snapshots(&root))
    })
    .await
}

#[tauri::command]
pub async fn library_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> CmdResult<SnapshotRestore> {
    reader::close_windows(&app, None);
    let library = state.library.clone();
    blocking(move || {
        let mut lib = library.lock_unread(None);
        // Again, for any opened during the wait.
        reader::close_windows(&app, None);
        app.state::<reader::OpenBooks>().release(None);
        lib.restore_snapshot(&file).map_err(err)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_library::SharedLibrary;
    use crate::upscale::Upscaler;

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
                    devices: Arc::default(),
                })
                .invoke_handler(tauri::generate_handler![library_list])
                .build(tauri::generate_context!(test = true))
                .unwrap();
            let main = crate::app_windows::WindowLabel::Main.to_string();
            let window = WebviewWindowBuilder::new(&app, main, WebviewUrl::default())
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
}
