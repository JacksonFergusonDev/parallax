//! Your library's books: listing, editing, removing and going back to a snapshot.

use parallax_epub::MetadataEdit;
use parallax_library::{BookDetail, ListedBookSummary, Snapshot, SnapshotRestore};
use tauri::ipc::JavaScriptChannelId;
use tauri::{AppHandle, Manager, State, Webview};

use crate::error::{CmdResult, err};
use crate::library_book::{LibraryBook, with_cover};
use crate::state::AppState;
use crate::{progress, reader};

// Off the main thread: a large library takes long enough to read that the
// window would otherwise stop responding.
#[tauri::command(async)]
pub fn library_list(state: State<AppState>) -> CmdResult<Vec<ListedBookSummary>> {
    state.library.lock().list_summaries().map_err(err)
}

#[tauri::command(async)]
pub fn library_book_detail(state: State<AppState>, id: i64) -> CmdResult<BookDetail> {
    state.library.lock().book_detail(id).map_err(err)
}

#[tauri::command]
pub fn library_update(
    state: State<AppState>,
    id: i64,
    edit: MetadataEdit,
) -> CmdResult<LibraryBook> {
    let mut lib = state.library.lock();
    let book = lib.update(id, &edit).map_err(err)?;
    Ok(with_cover(&lib, book))
}

#[tauri::command]
pub fn library_set_comic_kind(
    state: State<AppState>,
    id: i64,
    kind: parallax_library::Kind,
    direction: parallax_library::Direction,
) -> CmdResult<LibraryBook> {
    let mut lib = state.library.lock();
    let book = lib.set_comic_kind(id, kind, direction).map_err(err)?;
    Ok(with_cover(&lib, book))
}

#[tauri::command]
pub async fn library_comic_spreads(state: State<'_, AppState>, id: i64) -> CmdResult<usize> {
    state
        .library
        .run_blocking(move |lib| lib.comic_spreads(id).map_err(err))
        .await
}

#[tauri::command]
pub async fn library_remove(
    app: AppHandle,
    webview: Webview,
    state: State<'_, AppState>,
    ids: Vec<i64>,
    progress: Option<JavaScriptChannelId>,
) -> CmdResult<()> {
    reader::close_windows(&app, Some(&ids));
    let progress = progress.map(|id| id.channel_on(webview));
    state
        .library
        .run_blocking(move |lib| {
            app.state::<reader::OpenBooks>().release(Some(&ids));
            let detail = match ids.as_slice() {
                [id] => lib.book(*id).map_err(err)?.title,
                _ => format!("{} books", ids.len()),
            };
            lib.snapshot("remove", Some(&detail)).map_err(err)?;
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
pub fn library_snapshots(state: State<AppState>) -> Vec<Snapshot> {
    state.library.lock().snapshots()
}

#[tauri::command]
pub async fn library_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> CmdResult<SnapshotRestore> {
    reader::close_windows(&app, None);
    state
        .library
        .run_blocking(move |lib| {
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
                    kindles: Arc::default(),
                })
                .invoke_handler(tauri::generate_handler![library_list])
                .build(tauri::generate_context!(test = true))
                .unwrap();
            let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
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
