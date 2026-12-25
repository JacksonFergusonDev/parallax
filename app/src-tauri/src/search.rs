//! Searching inside books: the background thread that keeps the index up to
//! date, and the commands the main window asks it with.
//!
//! The thread reads one book at a time and rests as long as it worked, up to
//! [`REST`], so it stays out of the way. It opens its own handles, so nothing
//! else waits for it.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use parallax_search::{Options, Results, Search};
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget, Manager, State};

use crate::{AppState, CmdResult, err};

/// Time for the app to open before indexing begins.
const START: Duration = Duration::from_secs(5);
/// How often the library is checked for books added or removed.
const EVERY: Duration = Duration::from_secs(20);
/// The longest pause between one book and the next.
const REST: Duration = Duration::from_millis(500);
/// The event that reports indexing to the main window.
const CHANGED: &str = "search-index";

/// What the indexing thread is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Activity {
    indexing: bool,
    /// Books done and to do in the current pass.
    done: usize,
    total: usize,
    paused: bool,
    /// Why the last pass stopped short, if it did.
    error: Option<String>,
}

#[derive(Default)]
struct Shared {
    activity: Activity,
    /// Something asked for a pass now.
    woken: bool,
}

pub struct Indexer {
    search: Search,
    state: Mutex<Shared>,
    wake: Condvar,
}

impl Indexer {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn activity(&self) -> Activity {
        self.lock().activity.clone()
    }

    fn wake(&self) {
        self.lock().woken = true;
        self.wake.notify_all();
    }

    fn pause(&self, paused: bool) {
        self.lock().activity.paused = paused;
        self.wake();
    }

    fn report(&self, app: &AppHandle, change: impl FnOnce(&mut Activity)) {
        let activity = {
            let mut state = self.lock();
            let before = state.activity.clone();
            change(&mut state.activity);
            if state.activity == before {
                return;
            }
            state.activity.clone()
        };
        let _ = app.emit_to(EventTarget::webview_window("main"), CHANGED, activity);
    }

    /// Waits for the next pass to be due.
    fn wait(&self, at_most: Duration) {
        let state = self.lock();
        let (mut state, _) = self
            .wake
            .wait_timeout_while(state, at_most, |s| !s.woken)
            .unwrap_or_else(PoisonError::into_inner);
        state.woken = false;
    }

    fn pass(&self, app: &AppHandle) {
        if self.activity().paused {
            return;
        }
        let library = app.state::<AppState>().library.clone();
        // Windows can't move a book's folder while a file in it is open, so
        // there the library waits for the read in progress.
        let guard =
            || cfg!(windows).then(|| library.lock().unwrap_or_else(PoisonError::into_inner));
        let mut since: Option<Instant> = None;
        let result = self.search.sync_guarded(guard, |done, total| {
            if let Some(since) = since {
                std::thread::sleep(since.elapsed().min(REST));
            }
            since = Some(Instant::now());
            if self.activity().paused {
                return false;
            }
            self.report(app, |a| {
                a.indexing = true;
                a.done = done;
                a.total = total;
            });
            true
        });
        self.report(app, |a| {
            a.indexing = false;
            a.done = 0;
            a.total = 0;
            a.error = result.err().map(|e| e.to_string());
        });
    }
}

/// Starts indexing in the background; the thread lives as long as the app.
pub fn start(app: &AppHandle) -> tauri::Result<()> {
    let root = app
        .state::<AppState>()
        .library
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .root()
        .to_path_buf();
    let indexer = Arc::new(Indexer {
        search: Search::new(root),
        state: Mutex::default(),
        wake: Condvar::new(),
    });
    app.manage(indexer.clone());
    let app = app.clone();
    std::thread::Builder::new()
        .name("search-index".into())
        .spawn(move || {
            indexer.wait(START);
            loop {
                indexer.pass(&app);
                indexer.wait(EVERY);
            }
        })?;
    Ok(())
}

/// Passages in the library's books matching `query`, and books waiting to be
/// read are started on at once.
#[tauri::command]
pub async fn search_books(
    indexer: State<'_, Arc<Indexer>>,
    query: String,
    options: Option<Options>,
) -> CmdResult<Results> {
    let indexer = indexer.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let results = indexer
            .search
            .search(&query, &options.unwrap_or_default())
            .map_err(err)?;
        if results.status.pending() > 0 {
            indexer.wake();
        }
        Ok(results)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn search_activity(indexer: State<'_, Arc<Indexer>>) -> CmdResult<Activity> {
    Ok(indexer.activity())
}

#[tauri::command]
pub async fn search_pause(indexer: State<'_, Arc<Indexer>>, paused: bool) -> CmdResult<()> {
    indexer.pause(paused);
    Ok(())
}
