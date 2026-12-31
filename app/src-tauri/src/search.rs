//! Searching inside books: the background thread that keeps the index up to
//! date, and the commands the windows ask it with.
//!
//! The thread does nothing while searching inside books is off, but for
//! removing an index left behind. It reads one book at a time and rests as
//! long as it worked, up to [`REST`], so it stays out of the way. It opens its
//! own handles, so nothing else waits for it.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use parallax_library::Library;
use parallax_search::{
    Cancel, Info, LowSpace, Options, Results, SETTING, Search, Stamp, library_stamp, setting_value,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget, Manager, State};

use crate::{AppState, CmdResult, err, preferences, windows};

/// Time for the app to open before indexing begins.
const START: Duration = Duration::from_secs(5);
/// How often the library is checked for books added or removed.
const EVERY: Duration = Duration::from_secs(20);
/// How long after a pass that found books unavailable it's worth another.
const RETRY: Duration = Duration::from_mins(10);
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
    /// Another process, such as the CLI, is indexing.
    busy: bool,
    /// Indexing waits for this much room.
    low_space: Option<LowSpace>,
    /// Why the last pass stopped short, if it did.
    error: Option<String>,
    /// Counts the passes that changed what a search would find.
    changes: u64,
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
    /// Stops the latest search.
    query: Mutex<Cancel>,
}

/// What the thread remembers between looks, to leave alone what hasn't
/// changed.
#[derive(Default)]
struct Last {
    stamp: Option<Stamp>,
    /// Waiting on something the library's database won't show.
    waiting: bool,
    unavailable: Option<Instant>,
}

/// Holds the library still while a file in it is open. Only Windows needs it:
/// there a folder can't be moved or removed while a file in it is open.
fn guard<'a>(library: &'a Mutex<Library>) -> impl Fn() -> Option<MutexGuard<'a, Library>> {
    || cfg!(windows).then(|| library.lock().unwrap_or_else(PoisonError::into_inner))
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

    /// Cancels the search in progress and returns what stops the next.
    fn supersede(&self) -> Cancel {
        let mut current = self.query.lock().unwrap_or_else(PoisonError::into_inner);
        current.cancel();
        *current = Cancel::default();
        current.clone()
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
        let _ = app.emit_to(
            EventTarget::webview_window(windows::MAIN),
            CHANGED,
            activity,
        );
    }

    /// Waits for the next look to be due; true if something asked for it.
    fn wait(&self, at_most: Duration) -> bool {
        let state = self.lock();
        let (mut state, _) = self
            .wake
            .wait_timeout_while(state, at_most, |s| !s.woken)
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.woken)
    }

    /// Runs a pass if anything could have changed since the last.
    fn look(&self, app: &AppHandle, root: &Path, woken: bool, last: &mut Last) {
        // Taken before the pass, so a change made during it is seen next time.
        let stamp = library_stamp(root);
        let retry = last.unavailable.is_some_and(|at| at.elapsed() >= RETRY);
        if !woken && !last.waiting && !retry && last.stamp == Some(stamp) {
            return;
        }
        last.stamp = Some(stamp);
        last.waiting = false;
        match self.search.enabled() {
            Ok(true) => {}
            Ok(false) => {
                let removed = self.search.delete();
                self.report(app, |a| {
                    *a = Activity {
                        changes: a.changes,
                        error: removed.err().map(|e| e.to_string()),
                        ..Activity::default()
                    };
                });
                return;
            }
            Err(e) => {
                self.report(app, |a| a.error = Some(e.to_string()));
                return;
            }
        }
        if self.activity().paused {
            last.waiting = true;
            return;
        }
        let library = app.state::<AppState>().library.clone();
        let mut since: Option<Instant> = None;
        let result = self.search.sync_guarded(guard(&library), |done, total| {
            if let Some(since) = since {
                std::thread::sleep(since.elapsed().min(REST));
            }
            since = Some(Instant::now());
            if self.activity().paused || !self.search.enabled().unwrap_or(false) {
                return false;
            }
            self.report(app, |a| {
                a.indexing = true;
                a.done = done;
                a.total = total;
                a.low_space = None;
            });
            true
        });
        let synced = result.as_ref().ok().copied().unwrap_or_default();
        last.waiting = synced.busy || synced.low_space.is_some() || synced.cancelled;
        last.unavailable = (synced.unavailable > 0).then(Instant::now);
        self.report(app, |a| {
            a.indexing = false;
            a.done = 0;
            a.total = 0;
            a.busy = synced.busy;
            a.low_space = synced.low_space;
            a.error = result.err().map(|e| e.to_string());
            if synced.added + synced.removed + synced.failed > 0 {
                a.changes += 1;
            }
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
        search: Search::new(root.clone()),
        state: Mutex::default(),
        wake: Condvar::new(),
        query: Mutex::default(),
    });
    app.manage(indexer.clone());
    let app = app.clone();
    std::thread::Builder::new()
        .name("search-index".into())
        .spawn(move || {
            let mut last = Last::default();
            let mut woken = indexer.wait(START);
            loop {
                indexer.look(&app, &root, woken, &mut last);
                woken = indexer.wait(EVERY);
            }
        })?;
    Ok(())
}

/// Runs `work` off the main thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(err)?
}

/// Passages in the library's books matching `query`, and books waiting to be
/// read are started on at once. A new search stops the one before it.
#[tauri::command]
pub async fn search_books(
    app: AppHandle,
    indexer: State<'_, Arc<Indexer>>,
    query: String,
    options: Option<Options>,
) -> CmdResult<Results> {
    let indexer = indexer.inner().clone();
    let library = app.state::<AppState>().library.clone();
    let options = options.unwrap_or_default();
    // Asking for more of the same search leaves it be.
    let cancel = if options.book.is_none() && options.offset == 0 {
        indexer.supersede()
    } else {
        Cancel::default()
    };
    blocking(move || {
        let results = indexer
            .search
            .search_with(&query, &options, &cancel, guard(&library))
            .map_err(err)?;
        if results.status.pending() > 0 {
            indexer.wake();
        }
        Ok(results)
    })
    .await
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

/// Whether searching inside books is on, and the room it takes.
#[tauri::command]
pub async fn search_info(indexer: State<'_, Arc<Indexer>>) -> CmdResult<Info> {
    let indexer = indexer.inner().clone();
    blocking(move || indexer.search.info().map_err(err)).await
}

/// Turns searching inside books on or off. Off removes the index.
#[tauri::command]
pub async fn search_set_enabled(
    app: AppHandle,
    indexer: State<'_, Arc<Indexer>>,
    enabled: bool,
) -> CmdResult<Info> {
    let value = setting_value(enabled).map(str::to_owned);
    preferences::store(&app, &app.state::<AppState>(), SETTING, value)?;
    let indexer = indexer.inner().clone();
    if !enabled {
        indexer.supersede();
    }
    blocking(move || {
        if !enabled {
            indexer.search.delete().map_err(err)?;
        }
        indexer.wake();
        indexer.search.info().map_err(err)
    })
    .await
}
