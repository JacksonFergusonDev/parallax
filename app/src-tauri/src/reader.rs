//! Reader windows. A book can carry hostile scripts, so a window only ever
//! reaches the book in its own label, and never sees a file path.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use parallax_comic::Cbz;
use parallax_epub::{BookFile, Entry, SectionExtent, has_drm};
use parallax_library::{
    Book, DeviceReaderHighlight, Direction, Format, HighlightDraft, ReaderHighlight, ReaderPosition,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, State, Url, Webview, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

use crate::reader_place::{self, Places, ReaderPlace};
use crate::settings::{self, AppTheme};
use crate::{AppState, CmdResult, err};

pub const LABEL_PREFIX: &str = "reader-";
pub(crate) const SETTINGS_KEY: &str = "reader";

enum OpenBook {
    Epub(Box<BookFile>),
    Comic(Box<Cbz>),
}

#[derive(Default)]
enum ReaderFile {
    #[default]
    Pending,
    Open(OpenBook),
    Closed,
}

type ReaderSlot = Arc<Mutex<ReaderFile>>;

/// One slot per reader window, by book id. A closed slot cannot be reopened,
/// even by requests that cloned it before the window closed.
#[derive(Default)]
pub struct OpenBooks(Mutex<HashMap<i64, ReaderSlot>>, Places);

impl OpenBooks {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, ReaderSlot>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_current(&self, id: i64, slot: &ReaderSlot) -> bool {
        self.lock()
            .get(&id)
            .is_some_and(|current| Arc::ptr_eq(current, slot))
    }

    fn close_slot(slot: &ReaderSlot) {
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = ReaderFile::Closed;
    }

    fn window_closed(&self, id: i64, slot: &ReaderSlot) {
        let mut readers = self.lock();
        Self::close_slot(slot);
        if readers
            .get(&id)
            .is_some_and(|current| Arc::ptr_eq(current, slot))
        {
            readers.remove(&id);
            self.1.forget(id);
        }
    }

    /// Waits for active file reads. Call under the library lock before changing
    /// the files so a concurrent reader cannot open a handle into the old library.
    pub fn release(&self, ids: Option<&[i64]>) {
        self.lock().retain(|id, slot| {
            if ids.is_some_and(|ids| !ids.contains(id)) {
                return true;
            }
            Self::close_slot(slot);
            self.1.forget(*id);
            false
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    /// As the app is.
    Auto,
    Light,
    Sepia,
    Mist,
    Pine,
    Dusk,
    Dark,
    Contrast,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Flow {
    #[default]
    Paginated,
    Scrolled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Measure {
    Narrow,
    #[default]
    Medium,
    Wide,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Spread {
    /// Two pages side by side when the window is wide enough.
    #[default]
    Auto,
    Single,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Spacing {
    /// The publisher's line height.
    #[default]
    Book,
    Relaxed,
    Loose,
}

/// Each field falls back to its default, so settings saved by an older build
/// still load. Unknown values are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReaderSettings {
    /// Percent of the book's own text size.
    font_size: u16,
    theme: Theme,
    flow: Flow,
    /// How long a line may get.
    width: Measure,
    margins: Measure,
    spread: Spread,
    spacing: Spacing,
    /// Read-aloud speed, as a percent of normal.
    speech_rate: u16,
    /// The system voice to read aloud with, by its URI; `None` for the default.
    voice: Option<String>,
}

impl Default for ReaderSettings {
    fn default() -> Self {
        Self {
            font_size: 100,
            theme: Theme::Auto,
            flow: Flow::default(),
            width: Measure::default(),
            margins: Measure::default(),
            spread: Spread::default(),
            spacing: Spacing::default(),
            speech_rate: 100,
            voice: None,
        }
    }
}

const FONT_SIZES: std::ops::RangeInclusive<u16> = 80..=200;
const SPEECH_RATES: std::ops::RangeInclusive<u16> = 50..=300;
const MAX_VOICE: usize = 512;

impl ReaderSettings {
    fn check(&self) -> CmdResult<()> {
        let fits = FONT_SIZES.contains(&self.font_size)
            && SPEECH_RATES.contains(&self.speech_rate)
            && self.voice.as_ref().is_none_or(|v| v.len() <= MAX_VOICE);
        if fits {
            Ok(())
        } else {
            Err("those reader settings are out of range".to_owned())
        }
    }
}

/// The saved reader appearance, or the default.
pub fn saved_settings(lib: &parallax_library::Library) -> ReaderSettings {
    lib.setting(SETTINGS_KEY)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Saves the reader appearance and shows it in every reader but `from`, and
/// in the Settings window.
pub async fn store_settings(
    app: &AppHandle,
    state: &AppState,
    settings: ReaderSettings,
    from: Option<&str>,
) -> CmdResult<()> {
    settings.check()?;
    let library = state.library.clone();
    let json = serde_json::to_string(&settings).map_err(err)?;
    let saved = json.clone();
    tauri::async_runtime::spawn_blocking(move || {
        library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_setting(SETTINGS_KEY, Some(&saved))
            .map_err(err)
    })
    .await
    .map_err(err)??;
    let _ = app.emit_to(
        EventTarget::webview_window("settings"),
        "reader-settings-changed",
        &settings,
    );
    push(app, "settings", &json, from);
    Ok(())
}

/// Tells open readers the app's theme changed.
pub fn push_app_theme(app: &AppHandle, theme: AppTheme) {
    if let Ok(json) = serde_json::to_string(&theme) {
        push(app, "appTheme", &json, None);
    }
}

/// Requests closure of matching reader windows. File handles are released
/// separately while the library is locked for the mutation.
pub fn close_windows(app: &AppHandle, ids: Option<&[i64]>) {
    for (label, window) in app.webview_windows() {
        if let Ok(id) = book_id(&label)
            && ids.is_none_or(|ids| ids.contains(&id))
        {
            let _ = window.close();
        }
    }
}

/// The reader commands the menu sends, as the reader knows them.
pub(crate) const COMMANDS: [&str; 8] = [
    "edit.find",
    "book.larger",
    "book.smaller",
    "book.contents",
    "book.notes",
    "book.listen",
    "book.back",
    "book.forward",
];

/// Runs a menu command in the reader `label`. Only known commands are sent.
pub fn push_command(app: &AppHandle, label: &str, command: &str) {
    if !COMMANDS.contains(&command) || !label.starts_with(LABEL_PREFIX) {
        return;
    }
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('parallax-command', {{ detail: '{command}' }}))"
        ));
    }
}

/// Readers can't listen for events (a book could too), so the app sends
/// them `{ [name]: json }` as a DOM event. `json` is serialised from a typed
/// value, so it is data and nothing else.
fn push(app: &AppHandle, name: &str, json: &str, except: Option<&str>) {
    let script = format!(
        "window.dispatchEvent(new CustomEvent('parallax-settings', {{ detail: {{ {name}: {json} }} }}))"
    );
    for (label, window) in app.webview_windows() {
        if label.starts_with(LABEL_PREFIX) && Some(label.as_str()) != except {
            let _ = window.eval(&script);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum HighlightColor {
    Yellow,
    Green,
    Blue,
    Pink,
}

impl HighlightColor {
    fn name(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Pink => "pink",
        }
    }
}

/// A highlight as the reader sends it: typed and bounded, as it comes from
/// the same window as the book.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HighlightInput {
    cfi: String,
    href: String,
    fraction: f64,
    text: String,
    note: Option<String>,
    color: HighlightColor,
}

const MAX_CFI: usize = 4_096;
const MAX_HIGHLIGHT_TEXT: usize = 20_000;
const MAX_NOTE: usize = 50_000;

impl HighlightInput {
    fn draft(self, comic: bool) -> CmdResult<HighlightDraft> {
        let too_long = self.cfi.len() > MAX_CFI
            || self.href.len() > MAX_CFI
            || self.text.chars().count() > MAX_HIGHLIGHT_TEXT
            || self
                .note
                .as_ref()
                .is_some_and(|n| n.chars().count() > MAX_NOTE);
        if too_long {
            return Err("that highlight is too long to keep".to_owned());
        }
        if (!comic && !self.cfi.starts_with("epubcfi(")) || !self.fraction.is_finite() {
            return Err("that isn't a place in the book".to_owned());
        }
        Ok(HighlightDraft {
            cfi: self.cfi,
            href: self.href,
            fraction: self.fraction,
            text: self.text,
            note: self.note,
            color: self.color.name().to_owned(),
        })
    }
}

#[derive(Serialize)]
pub struct ReaderBook {
    title: String,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sections: Vec<SectionExtent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comic: Option<ComicBook>,
    position: Option<ReaderPosition>,
    /// Where this window was asked to open, ahead of `position`.
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<ReaderPlace>,
    settings: ReaderSettings,
    app_theme: AppTheme,
}

#[derive(Serialize)]
struct ComicBook {
    direction: Direction,
    cover: usize,
    pages: Vec<ComicPage>,
    chapters: Vec<parallax_comic::Chapter>,
}

#[derive(Serialize)]
struct ComicPage {
    width: u32,
    height: u32,
}

fn comic_page_index(reference: &str, count: usize) -> CmdResult<usize> {
    reference
        .strip_prefix("comic-page/")
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&i| i < count)
        .ok_or_else(|| "that isn't a page in this comic".to_owned())
}

fn validate_comic_page(book: &Book, reference: &str) -> CmdResult<()> {
    let count = book
        .pages
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    comic_page_index(reference, count).map(|_| ())
}

fn book_id(label: &str) -> CmdResult<i64> {
    label
        .strip_prefix(LABEL_PREFIX)
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| "not a reader window".to_owned())
}

/// The reader's own page and the frames it makes. Everything else is a book
/// trying to take a frame somewhere else.
fn may_navigate_for(url: &Url, is_windows: bool, is_dev: bool) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "blob" => {
            is_dev
                || url.path().starts_with("tauri://localhost/")
                || (is_windows && url.path().starts_with("http://tauri.localhost/"))
        }
        "about" => matches!(url.path(), "blank" | "srcdoc"),
        "http" => {
            (is_dev && url.host_str() == Some("localhost"))
                || (is_windows && url.host_str() == Some("tauri.localhost") && url.port().is_none())
        }
        _ => false,
    }
}

fn may_navigate(url: &Url) -> bool {
    may_navigate_for(url, cfg!(windows), tauri::is_dev())
}

/// Opens `id` in its own window, or brings that window forward, and with
/// `place` shows that spot in it.
#[tauri::command]
pub async fn reader_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    place: Option<ReaderPlace>,
) -> CmdResult<()> {
    if let Some(place) = &place {
        place.check()?;
    }
    let label = format!("{LABEL_PREFIX}{id}");
    if let Some(window) = app.get_webview_window(&label) {
        window.unminimize().map_err(err)?;
        window.set_focus().map_err(err)?;
        show_place(&app, id, place);
        return Ok(());
    }
    let library = state.library.clone();
    let title = tauri::async_runtime::spawn_blocking(move || -> CmdResult<String> {
        let lib = library.lock().unwrap_or_else(PoisonError::into_inner);
        let book = lib.book(id).map_err(err)?;
        if book.format == Format::Epub && has_drm(&lib.book_file(id)).map_err(err)? {
            return Err(format!(
                "{} is DRM-protected, so it can't be read here",
                book.title
            ));
        }
        Ok(book.title)
    })
    .await
    .map_err(err)??;

    if settings::is(&state, settings::READER_WINDOWS, "one") {
        // One reader: this book takes the place of any other.
        for (other, window) in app.webview_windows() {
            if other.starts_with(LABEL_PREFIX) {
                window.close().map_err(err)?;
            }
        }
    }
    let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("reader.html".into()))
        .title(title)
        .inner_size(860.0, 1000.0)
        .min_inner_size(420.0, 520.0)
        // Separate storage from the main window.
        .incognito(true)
        // A covered window otherwise stalls, and can stop altogether.
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        .on_navigation(may_navigate)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    #[cfg(feature = "e2e")]
    let builder = crate::e2e::reader_window(builder);
    let open = app.state::<OpenBooks>();
    let slot = ReaderSlot::default();
    {
        let mut readers = open.lock();
        if readers.contains_key(&id) {
            drop(readers);
            show_place(&app, id, place);
            return Ok(());
        }
        open.1.opening(id, place);
        readers.insert(id, slot.clone());
    }
    let window = match builder.build() {
        Ok(window) => window,
        Err(error) => {
            open.window_closed(id, &slot);
            return Err(err(error));
        }
    };
    #[cfg(windows)]
    crate::win_reader::guard_subframes(&window, may_navigate);
    let handle = app.clone();
    let window_slot = slot.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            handle.state::<OpenBooks>().window_closed(id, &window_slot);
        }
    });
    if !open.is_current(id, &slot) {
        window.close().map_err(err)?;
    }
    Ok(())
}

/// Sends `place` to the window that has `id`, now or once it starts.
fn show_place(app: &AppHandle, id: i64, place: Option<ReaderPlace>) {
    let Some(place) = place else { return };
    if let Some(place) = app.state::<OpenBooks>().1.deliver(id, place)
        && let Some(window) = app.get_webview_window(&format!("{LABEL_PREFIX}{id}"))
    {
        reader_place::push(&window, &place);
    }
}

/// What the window needs to start: the book's files and where it left off.
#[tauri::command]
pub async fn reader_book(
    app: AppHandle,
    webview: Webview,
    state: State<'_, AppState>,
    open: State<'_, OpenBooks>,
    speech_available: bool,
) -> CmdResult<ReaderBook> {
    let id = book_id(webview.label())?;
    let slot = open
        .lock()
        .get(&id)
        .cloned()
        .ok_or("the reader is closed")?;
    let library = state.library.clone();
    let app_theme = AppTheme::saved(&state);
    let window_slot = slot.clone();
    let (mut book, can_speak) = tauri::async_runtime::spawn_blocking(move || {
        let lib = library.lock().unwrap_or_else(PoisonError::into_inner);
        let mut file = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*file, ReaderFile::Closed) {
            return Err("the reader is closed".into());
        }
        let Book {
            title,
            format,
            direction,
            repaired,
            ..
        } = lib.book(id).map_err(err)?;
        let position = lib.reader_position(id).map_err(err)?;
        let settings = saved_settings(&lib);
        let path = lib.book_file(id);
        if matches!(*file, ReaderFile::Pending) {
            *file = ReaderFile::Open(match format {
                Format::Epub => OpenBook::Epub(Box::new(
                    if repaired {
                        BookFile::open_repaired(&path)
                    } else {
                        BookFile::open(&path)
                    }
                    .map_err(err)?,
                )),
                Format::Cbz => OpenBook::Comic(Box::new(Cbz::open(&path).map_err(err)?)),
            });
        }
        drop(lib);
        let (entries, sections, comic) = match &mut *file {
            ReaderFile::Open(OpenBook::Epub(epub)) => {
                let entries = epub.entries().map_err(err)?;
                let sections = epub.section_extents().unwrap_or_default();
                (entries, sections, None)
            }
            ReaderFile::Open(OpenBook::Comic(cbz)) => {
                let pages = (0..cbz.pages().len())
                    .map(|i| {
                        let (width, height) =
                            cbz.page_dimensions(i).ok().flatten().unwrap_or((0, 0));
                        ComicPage { width, height }
                    })
                    .collect();
                (
                    Vec::new(),
                    Vec::new(),
                    Some(ComicBook {
                        direction,
                        cover: cbz.cover_index(),
                        chapters: cbz.chapters(),
                        pages,
                    }),
                )
            }
            ReaderFile::Pending | ReaderFile::Closed => return Err("the reader is closed".into()),
        };
        CmdResult::Ok((
            ReaderBook {
                title,
                entries,
                sections,
                comic,
                position,
                place: None,
                settings,
                app_theme,
            },
            format == Format::Epub && speech_available,
        ))
    })
    .await
    .map_err(err)??;
    book.place = open.1.start(id);
    let label = webview.label().to_owned();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        if handle.state::<OpenBooks>().is_current(id, &window_slot) {
            crate::menu::reader_speech(&handle, label, can_speak);
        }
    })
    .map_err(err)?;
    Ok(book)
}

/// One file from the window's book.
#[tauri::command]
pub async fn reader_entry(
    webview: Webview,
    open: State<'_, OpenBooks>,
    name: String,
) -> CmdResult<Response> {
    let id = book_id(webview.label())?;
    let book = open
        .lock()
        .get(&id)
        .cloned()
        .ok_or_else(|| "the book isn't open".to_owned())?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        match &mut *book.lock().unwrap_or_else(PoisonError::into_inner) {
            ReaderFile::Open(OpenBook::Epub(epub)) => epub.read(&name).map_err(err),
            ReaderFile::Open(OpenBook::Comic(cbz)) => {
                let index = comic_page_index(&name, cbz.pages().len())?;
                let bytes = cbz.read_page(index).map_err(err)?;
                parallax_comic::shape::image_dimensions(&bytes)
                    .ok_or("this comic page is not a supported image")?;
                Ok(bytes)
            }
            ReaderFile::Pending | ReaderFile::Closed => Err("the book isn't open".to_owned()),
        }
    })
    .await
    .map_err(err)??;
    Ok(Response::new(data))
}

#[tauri::command]
pub async fn reader_save_position(
    webview: Webview,
    state: State<'_, AppState>,
    position: ReaderPosition,
) -> CmdResult<()> {
    let id = book_id(webview.label())?;
    let library = state.library.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lib = library.lock().unwrap_or_else(PoisonError::into_inner);
        let book = lib.book(id).map_err(err)?;
        if book.format == Format::Cbz {
            validate_comic_page(&book, &position.href)?;
            if !position.cfi.is_empty() || !position.fraction.is_finite() {
                return Err("that isn't a place in the comic".into());
            }
        }
        lib.set_reader_position(id, &position).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Takes a typed value, so a book can only ever store valid settings.
#[tauri::command]
pub async fn reader_save_settings(
    app: AppHandle,
    webview: Webview,
    state: State<'_, AppState>,
    settings: ReaderSettings,
) -> CmdResult<()> {
    book_id(webview.label())?;
    store_settings(&app, &state, settings, Some(webview.label())).await
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum StoredHighlight {
    Device(DeviceReaderHighlight),
    Reader(ReaderHighlight),
}

/// The window's book's highlights, in reading order.
#[tauri::command]
pub async fn reader_highlights(
    webview: Webview,
    state: State<'_, AppState>,
) -> CmdResult<Vec<StoredHighlight>> {
    let id = book_id(webview.label())?;
    let library = state.library.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lib = library.lock().unwrap_or_else(PoisonError::into_inner);
        let device = lib.device_reader_highlights(id).map_err(err)?;
        let reader = lib.reader_highlights(id).map_err(err)?;
        Ok(device
            .into_iter()
            .map(StoredHighlight::Device)
            .chain(reader.into_iter().map(StoredHighlight::Reader))
            .collect())
    })
    .await
    .map_err(err)?
}

/// Adds a highlight, or with `id` changes one, in the window's book only.
#[tauri::command]
pub async fn reader_save_highlight(
    webview: Webview,
    state: State<'_, AppState>,
    id: Option<i64>,
    highlight: HighlightInput,
) -> CmdResult<ReaderHighlight> {
    let book = book_id(webview.label())?;
    let library = state.library.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let lib = library.lock().unwrap_or_else(PoisonError::into_inner);
        let book = lib.book(book).map_err(err)?;
        let comic = book.format == Format::Cbz;
        if comic {
            validate_comic_page(&book, &highlight.href)?;
            if highlight.cfi != highlight.href {
                return Err("that isn't a bookmark in this comic".into());
            }
        }
        let draft = highlight.draft(comic)?;
        lib.save_reader_highlight(book.id, id, &draft).map_err(err)
    })
    .await
    .map_err(err)?;
    if saved.is_ok() {
        highlights_changed(webview.app_handle());
    }
    saved
}

#[tauri::command]
pub async fn reader_delete_highlight(
    webview: Webview,
    state: State<'_, AppState>,
    id: i64,
) -> CmdResult<()> {
    let book = book_id(webview.label())?;
    let library = state.library.clone();
    let deleted = tauri::async_runtime::spawn_blocking(move || {
        library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .delete_reader_highlight(book, id)
            .map_err(err)
    })
    .await
    .map_err(err)?;
    if deleted.is_ok() {
        highlights_changed(webview.app_handle());
    }
    deleted
}

/// Looks up a word or short phrase in the bundled offline English dictionary.
#[tauri::command]
pub async fn reader_define(
    webview: Webview,
    query: String,
) -> CmdResult<Option<parallax_dictionary::LookupResult>> {
    book_id(webview.label())?;
    if query.is_empty() || query.len() > parallax_dictionary::MAX_QUERY_BYTES {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || parallax_dictionary::lookup(&query))
        .await
        .map_err(err)
}

/// Tells the library window, which shows highlights and counts them.
fn highlights_changed(app: &AppHandle) {
    let _ = app.emit_to(
        EventTarget::webview_window("main"),
        "highlights-changed",
        (),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_only_reaches_the_book_in_its_label() {
        assert_eq!(book_id("reader-42"), Ok(42));
        assert!(book_id("main").is_err());
        assert!(book_id("reader-").is_err());
        assert!(book_id("reader-1-2").is_err());
    }

    #[test]
    fn comic_entries_only_address_pages_in_the_open_book() {
        assert_eq!(comic_page_index("comic-page/0", 3), Ok(0));
        assert_eq!(comic_page_index("comic-page/2", 3), Ok(2));
        for name in [
            "comic-page/3",
            "comic-page/-1",
            "comic-page/../0",
            "1.jpg",
            "ComicInfo.xml",
        ] {
            assert!(comic_page_index(name, 3).is_err());
        }
    }

    #[test]
    fn frames_stay_inside_the_reader() {
        let check = |url: &str, is_windows: bool, is_dev: bool| {
            may_navigate_for(&url.parse().unwrap(), is_windows, is_dev)
        };

        // macOS / Linux release
        let unix_release = |url: &str| check(url, false, false);
        assert!(unix_release("tauri://localhost/reader.html"));
        assert!(unix_release("about:srcdoc"));
        assert!(unix_release("about:blank"));
        assert!(unix_release("blob:tauri://localhost/6f1c"));
        assert!(!unix_release("http://tauri.localhost/reader.html"));
        assert!(!unix_release("blob:http://tauri.localhost/6f1c"));
        assert!(!unix_release("http://localhost:1420/reader.html"));
        assert!(!unix_release("blob:http://localhost:1420/6f1c"));
        assert!(!unix_release("https://example.com/"));
        assert!(!unix_release("http://example.com/"));
        assert!(!unix_release("http://127.0.0.1:8931/"));
        assert!(!unix_release("file:///etc/passwd"));
        assert!(!unix_release("data:text/html,x"));
        assert!(!unix_release("javascript:alert(1)"));
        assert!(!unix_release("tauri://evil/"));
        assert!(!unix_release("blob:tauri://localhost.evil/6f1c"));
        assert!(!unix_release("blob:http://evil/6f1c"));
        assert!(!unix_release("about:config"));

        // macOS / Linux dev
        let unix_dev = |url: &str| check(url, false, true);
        assert!(unix_dev("tauri://localhost/reader.html"));
        assert!(unix_dev("http://localhost:1420/reader.html"));
        assert!(unix_dev("blob:http://localhost:1420/6f1c"));
        assert!(!unix_dev("http://tauri.localhost/reader.html"));
        assert!(!unix_dev("http://example.com/"));
        assert!(!unix_dev("https://example.com/"));

        // Windows WebView2 release
        let win_release = |url: &str| check(url, true, false);
        assert!(win_release("http://tauri.localhost/reader.html"));
        assert!(win_release("blob:http://tauri.localhost/6f1c"));
        assert!(win_release("tauri://localhost/reader.html"));
        assert!(win_release("blob:tauri://localhost/6f1c"));
        assert!(win_release("about:srcdoc"));
        assert!(win_release("about:blank"));
        assert!(!win_release("http://tauri.localhost.evil/"));
        assert!(!win_release("http://tauri.localhost:8080/reader.html"));
        assert!(!win_release("blob:http://tauri.localhost.evil/6f1c"));
        assert!(!win_release("blob:http://evil/6f1c"));
        assert!(!win_release("http://example.com/"));
        assert!(!win_release("http://localhost:1420/reader.html"));
        assert!(!win_release("https://example.com/"));
        assert!(!win_release("file:///etc/passwd"));
        assert!(!win_release("javascript:alert(1)"));

        // Windows WebView2 dev
        let win_dev = |url: &str| check(url, true, true);
        assert!(win_dev("http://tauri.localhost/reader.html"));
        assert!(win_dev("blob:http://tauri.localhost/6f1c"));
        assert!(win_dev("http://localhost:1420/reader.html"));
        assert!(win_dev("blob:http://localhost:1420/6f1c"));
        assert!(!win_dev("http://tauri.localhost.evil/"));
        assert!(!win_dev("http://example.com/"));
        assert!(!win_dev("https://example.com/"));

        // Current platform wrapper
        assert!(may_navigate(
            &"tauri://localhost/reader.html".parse().unwrap()
        ));
        assert!(!may_navigate(&"https://example.com/".parse().unwrap()));
    }

    #[test]
    fn settings_reject_anything_unexpected() {
        assert!(
            serde_json::from_str::<ReaderSettings>(r#"{"fontSize":120,"theme":"dark"}"#).is_ok()
        );
        assert!(serde_json::from_str::<ReaderSettings>(r#"{"fontSize":120,"theme":"x"}"#).is_err());
        assert!(serde_json::from_str::<ReaderSettings>(r#"{"flow":"sideways"}"#).is_err());
    }

    #[test]
    fn settings_from_an_older_build_still_load() {
        let old: ReaderSettings =
            serde_json::from_str(r#"{"fontSize":120,"theme":"dark"}"#).unwrap();
        assert_eq!(old.font_size, 120);
        assert_eq!(old.flow, Flow::Paginated);
        assert_eq!(old.width, Measure::Medium);
        assert_eq!(old.speech_rate, 100);
        assert_eq!(old.voice, None);
        let all = r#"{"fontSize":90,"theme":"contrast","flow":"scrolled","width":"wide","margins":"narrow","spread":"single","spacing":"loose","speechRate":125,"voice":"com.apple.voice.Ava"}"#;
        let new: ReaderSettings = serde_json::from_str(all).unwrap();
        assert_eq!(serde_json::to_string(&new).unwrap(), all);
    }

    #[test]
    fn settings_out_of_range_are_refused() {
        let with = |json: &str| {
            serde_json::from_str::<ReaderSettings>(json)
                .unwrap()
                .check()
        };
        assert!(with("{}").is_ok());
        assert!(with(r#"{"fontSize":1000}"#).is_err());
        assert!(with(r#"{"speechRate":0}"#).is_err());
        assert!(with(&format!(r#"{{"voice":"{}"}}"#, "v".repeat(600))).is_err());
    }

    #[test]
    fn highlights_are_checked_before_they_are_kept() {
        let input = |json: &str| serde_json::from_str::<HighlightInput>(json);
        let good = r#"{"cfi":"epubcfi(/6/2!/4/2,/1:0,/1:5)","href":"c1.xhtml","fraction":0.2,"text":"Hello","note":null,"color":"green"}"#;
        assert_eq!(input(good).unwrap().draft(false).unwrap().color, "green");
        assert!(input(&good.replace("green", "red")).is_err());
        assert!(
            input(&good.replace("epubcfi(", "javascript:("))
                .unwrap()
                .draft(false)
                .is_err()
        );
        let huge = good.replace("Hello", &"x".repeat(MAX_HIGHLIGHT_TEXT + 1));
        assert!(input(&huge).unwrap().draft(false).is_err());
    }
}
