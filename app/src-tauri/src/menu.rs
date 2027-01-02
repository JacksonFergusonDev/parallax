//! The menu bar. Commands for the library and Kobo go to the main window,
//! which runs them as its buttons do and reports which are available; book
//! commands go to the reader in front. A window that handles a shortcut
//! itself stops the menu running it a second time.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Deserialize;
use tauri::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::about::REPOSITORY;
use crate::app_windows::{WindowLabel, show_library};
use crate::error::CmdResult;
use crate::events::Event;
use crate::{about, reader_events, settings, updates};

const SITE: &str = "https://parallax.jacksonferguson.me";
/// The event the main window gets with a menu command's id.
pub const COMMAND: Event<String> = Event::new("menu-command");

/// Where a menu item's command goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The main window, which says whether it's available.
    Main,
    /// The reader in front.
    Reader,
    /// The main window or the reader in front, whichever was used last.
    Front,
    /// Handled here.
    App,
}

/// Every command, by id: its label, shortcut, where it goes and whether it's
/// a checkmark item. Ids name the window's handler, so keep them in step
/// with `app/src/menu.ts` and the reader.
struct Command {
    id: &'static str,
    label: &'static str,
    accelerator: Option<&'static str>,
    target: Target,
    check: bool,
}

const fn command(id: &'static str, label: &'static str, target: Target) -> Command {
    Command {
        id,
        label,
        accelerator: None,
        target,
        check: false,
    }
}

const fn key(mut c: Command, accelerator: &'static str) -> Command {
    c.accelerator = Some(accelerator);
    c
}

const fn check(mut c: Command) -> Command {
    c.check = true;
    c
}

use Target::{App, Front, Main, Reader};

/// The library's and Kobo view's sort keys; each view enables its own.
const SORTS: [(&str, &str); 11] = [
    ("title", "Title"),
    ("author", "Author"),
    ("series", "Series"),
    ("tags", "Tags"),
    ("pages", "Pages"),
    ("progress", "Progress"),
    ("status", "Status"),
    ("last_read", "Last Read"),
    ("kobo", "On Kobo"),
    ("added", "Date Added"),
    ("color", "Colour"),
];

const ABOUT: Command = command("about", "About Parallax", App);
const CHECK_UPDATES: Command = command("updates.check", "Check for Updates…", App);
const SETTINGS: Command = key(command("settings", "Settings…", App), "CmdOrCtrl+,");

const FILE: &[Command] = &[
    key(command("file.add", "Add Books…", Main), "CmdOrCtrl+O"),
    command("file.calibre", "Import from calibre…", Main),
    command("file.goodreads", "Import from Goodreads…", Main),
    key(
        command("file.export", "Export Library…", Main),
        "CmdOrCtrl+Shift+S",
    ),
    command("kobo.addAll", "Add All from Kobo to Library", Main),
];

const FIND: Command = key(command("edit.find", "Find", Front), "CmdOrCtrl+F");
const FIND_INSIDE: Command = key(
    command("edit.findInside", "Search Inside Books…", Main),
    "CmdOrCtrl+Shift+F",
);

const VIEWS: &[Command] = &[
    check(key(command("view.library", "Library", Main), "CmdOrCtrl+1")),
    check(key(command("view.device", "On Kobo", Main), "CmdOrCtrl+2")),
    check(key(command("view.reading", "Reading", Main), "CmdOrCtrl+3")),
    check(command("view.goodreads", "Goodreads Insights", Main)),
];

const LAYOUTS: &[Command] = &[
    check(command("view.grid", "as Covers", Main)),
    check(command("view.list", "as List", Main)),
];

const SORT_ORDER: &[Command] = &[
    check(command("sort.desc", "Descending", Main)),
    check(command("sort.asc", "Ascending", Main)),
];

const TEXT_SIZE: &[Command] = &[
    key(command("book.larger", "Larger Text", Reader), "CmdOrCtrl+="),
    key(
        command("book.smaller", "Smaller Text", Reader),
        "CmdOrCtrl+-",
    ),
];

const LIBRARY_TOOLS: &[Command] = &[
    command("library.tune_up", "Tune Up Library…", Main),
    command("library.enhance", "Find Metadata…", Main),
    command("library.duplicates", "Find Duplicates…", Main),
    command("library.check", "Check Library…", Main),
    command("library.tidy", "Tidy Genres…", Main),
];

const LIBRARY_CHANGES: &[Command] = &[
    command("library.remove", "Remove from Library…", Main),
    command("library.revert", "Revert Library Changes…", Main),
];

const KOBO_SEND: &[Command] = &[
    command("kobo.send", "Send to Kobo", Main),
    command("kobo.update", "Update on Kobo", Main),
];

const KOBO_BOOKS: &[Command] = &[
    command("kobo.organise", "Enhance and Organise…", Main),
    command("kobo.rules", "Automatic Collections…", Main),
    command("kobo.folders", "Folders → Collections…", Main),
    command("kobo.duplicates", "Find Duplicates on Kobo…", Main),
];

const KOBO_CARE: &[Command] = &[
    command("kobo.revert", "Revert Kobo Changes…", Main),
    command("kobo.tidy", "Remove macOS Clutter", Main),
    command("kobo.check", "Check This Kobo…", Main),
    command("kobo.about", "About This Kobo…", Main),
];

const EJECT: Command = key(command("kobo.eject", "Eject Kobo", Main), "CmdOrCtrl+E");

const BOOK_PANELS: &[Command] = &[
    command("book.contents", "Contents", Reader),
    command("book.notes", "Highlights and Notes", Reader),
    command("book.listen", "Read Aloud", Reader),
];

const BOOK_HISTORY: &[Command] = &[
    key(command("book.back", "Back", Reader), "CmdOrCtrl+["),
    key(command("book.forward", "Forward", Reader), "CmdOrCtrl+]"),
];

const LIBRARY_WINDOW: Command = key(command("window.library", "Library", App), "CmdOrCtrl+0");

#[cfg(not(target_os = "macos"))]
const CLOSE_WINDOW: Command = key(command("window.close", "Close Window", App), "CmdOrCtrl+W");
#[cfg(not(target_os = "macos"))]
const QUIT: Command = key(
    command("app.quit", if cfg!(windows) { "Exit" } else { "Quit" }, App),
    "CmdOrCtrl+Q",
);
#[cfg(not(target_os = "macos"))]
const FULLSCREEN: Command = key(command("view.fullscreen", "Toggle Full Screen", App), "F11");

const HELP: &[Command] = &[
    command("help.welcome", "Welcome to Parallax…", Main),
    command("help.guide", "Parallax Help", App),
    command("help.devices", "Supported Kobo Models", App),
    command("help.releases", "Release Notes", App),
    command("help.issue", "Report an Issue…", App),
];

/// What a window says about one of its commands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ItemState {
    enabled: bool,
    #[serde(default)]
    checked: Option<bool>,
}

/// The built items, and what decides whether each is available.
#[derive(Default)]
pub struct MenuState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    items: HashMap<String, (Target, Item)>,
    /// What the main window last reported; empty while it's closed.
    main: HashMap<String, ItemState>,
    /// The main window or reader used last.
    front: Option<WindowLabel>,
    speech_readers: HashSet<WindowLabel>,
}

impl MenuState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn reader_in_front(&self) -> Option<WindowLabel> {
        self.front.filter(|label| label.is_reader())
    }

    /// Whether `id`, going to `target`, can run now, and its checkmark.
    fn state(&self, id: &str, target: Target) -> ItemState {
        let main = self.main.get(id).copied().unwrap_or_default();
        match target {
            App => ItemState {
                enabled: true,
                checked: None,
            },
            Main => main,
            Reader => ItemState {
                enabled: self.reader_in_front().is_some_and(|label| {
                    id != "book.listen" || self.speech_readers.contains(&label)
                }),
                checked: None,
            },
            Front => ItemState {
                enabled: self.reader_in_front().is_some() || main.enabled,
                checked: None,
            },
        }
    }

    /// Shows every item's current state.
    fn refresh(&self) {
        for (id, (target, item)) in &self.items {
            let state = self.state(id, *target);
            match item {
                MenuItemKind::MenuItem(item) => {
                    let _ = item.set_enabled(state.enabled);
                }
                MenuItemKind::Check(item) => {
                    let _ = item.set_enabled(state.enabled);
                    let _ = item.set_checked(state.checked.unwrap_or(false));
                }
                _ => {}
            }
        }
    }
}

/// The main window's report of which commands it can run now.
#[tauri::command]
pub fn menu_state(state: State<MenuState>, items: HashMap<String, ItemState>) {
    let mut inner = state.lock();
    inner.main = items;
    inner.refresh();
}

/// Whether book commands can go to `label`'s window: the library or a reader.
fn is_primary(label: WindowLabel) -> bool {
    label == WindowLabel::Main || label.is_reader()
}

/// Notes the window used last, which book commands and Find go to.
pub fn focused(app: &AppHandle, label: &str) {
    let Some(label) = WindowLabel::parse(label).filter(|&label| is_primary(label)) else {
        return;
    };
    let state = app.state::<MenuState>();
    let mut inner = state.lock();
    inner.front = Some(label);
    inner.refresh();
}

/// Records whether this reader can run Read Aloud.
pub fn reader_speech(app: &AppHandle, label: WindowLabel, available: bool) {
    let state = app.state::<MenuState>();
    let mut inner = state.lock();
    if available {
        inner.speech_readers.insert(label);
    } else {
        inner.speech_readers.remove(&label);
    }
    inner.refresh();
}

/// Forgets a closed window: a closed main window can't run commands, and a
/// closed reader can't be in front.
pub fn closed(app: &AppHandle, label: &str) {
    let Some(label) = WindowLabel::parse(label) else {
        return;
    };
    {
        let state = app.state::<MenuState>();
        let mut inner = state.lock();
        if label == WindowLabel::Main {
            inner.main.clear();
        }
        inner.speech_readers.remove(&label);
        if inner.front == Some(label) {
            inner.front = None;
        }
        inner.refresh();
    }
    #[cfg(not(target_os = "macos"))]
    if is_primary(label) {
        let has_primary = app
            .webview_windows()
            .keys()
            .filter_map(|other| WindowLabel::parse(other))
            .any(|other| other != label && is_primary(other));
        if !has_primary {
            for utility in [WindowLabel::About, WindowLabel::Settings] {
                if let Some(window) = utility.window(app) {
                    let _ = window.close();
                }
            }
        }
    }
}

type Wry = tauri::Wry;
type Item = MenuItemKind<Wry>;

/// Makes items and remembers each with where its command goes.
struct Items<'a> {
    app: &'a AppHandle,
    built: HashMap<String, (Target, Item)>,
}

impl Items<'_> {
    fn item(
        &mut self,
        id: &str,
        label: &str,
        accelerator: Option<&str>,
        target: Target,
        is_check: bool,
    ) -> tauri::Result<Item> {
        let kind = if is_check {
            MenuItemKind::Check(CheckMenuItem::with_id(
                self.app,
                id,
                label,
                false,
                false,
                accelerator,
            )?)
        } else {
            MenuItemKind::MenuItem(MenuItem::with_id(
                self.app,
                id,
                label,
                target == App,
                accelerator,
            )?)
        };
        self.built.insert(id.to_owned(), (target, kind.clone()));
        Ok(kind)
    }

    fn command(&mut self, c: &Command) -> tauri::Result<Item> {
        self.item(c.id, c.label, c.accelerator, c.target, c.check)
    }

    fn group(&mut self, commands: &[Command]) -> tauri::Result<Vec<Item>> {
        commands.iter().map(|c| self.command(c)).collect()
    }
}

/// `groups` with a separator between each.
fn join<'a>(
    groups: &[&[&'a dyn IsMenuItem<Wry>]],
    separator: &'a PredefinedMenuItem<Wry>,
) -> Vec<&'a dyn IsMenuItem<Wry>> {
    let mut out: Vec<&'a dyn IsMenuItem<Wry>> = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            out.push(separator);
        }
        out.extend_from_slice(group);
    }
    out
}

fn refs(items: &[Item]) -> Vec<&dyn IsMenuItem<Wry>> {
    items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect()
}

/// Builds the menu bar and keeps its items for [`menu_state`].
#[allow(clippy::too_many_lines)]
pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let mut items = Items {
        app,
        built: HashMap::new(),
    };
    let about_item = items.command(&ABOUT)?;
    let updates_item = items.command(&CHECK_UPDATES)?;
    let settings_item = items.command(&SETTINGS)?;
    let file = items.group(FILE)?;
    let find = items.command(&FIND)?;
    let find_inside = items.command(&FIND_INSIDE)?;
    let views = items.group(VIEWS)?;
    let layouts = items.group(LAYOUTS)?;
    let mut sorts = vec![items.command(&check(command("sort.default", "Default Order", Main)))?];
    for (sort, label) in SORTS {
        sorts.push(items.item(&format!("sort.{sort}"), label, None, Main, true)?);
    }
    let sort_order = items.group(SORT_ORDER)?;
    let text_size = items.group(TEXT_SIZE)?;
    let library_tools = items.group(LIBRARY_TOOLS)?;
    let library_changes = items.group(LIBRARY_CHANGES)?;
    let kobo_send = items.group(KOBO_SEND)?;
    let kobo_books = items.group(KOBO_BOOKS)?;
    let kobo_care = items.group(KOBO_CARE)?;
    let eject = items.command(&EJECT)?;
    let book_panels = items.group(BOOK_PANELS)?;
    let book_history = items.group(BOOK_HISTORY)?;
    let library_window = items.command(&LIBRARY_WINDOW)?;
    let help = items.group(HELP)?;

    let sep = PredefinedMenuItem::separator(app)?;
    #[cfg(not(target_os = "linux"))]
    let cut = PredefinedMenuItem::cut(app, None)?;
    #[cfg(not(target_os = "linux"))]
    let copy = PredefinedMenuItem::copy(app, None)?;
    #[cfg(not(target_os = "linux"))]
    let paste = PredefinedMenuItem::paste(app, None)?;
    #[cfg(not(target_os = "linux"))]
    let select_all = PredefinedMenuItem::select_all(app, None)?;

    let sort_menu = Submenu::with_items(
        app,
        "Sort By",
        true,
        &join(&[&refs(&sorts), &refs(&sort_order)], &sep),
    )?;
    let mut layout_items = refs(&layouts);
    layout_items.push(&sort_menu);

    let library_menu = Submenu::with_items(
        app,
        "Library",
        true,
        &join(&[&refs(&library_tools), &refs(&library_changes)], &sep),
    )?;
    let kobo_menu = Submenu::with_items(
        app,
        "Kobo",
        true,
        &join(
            &[
                &refs(&kobo_send),
                &refs(&kobo_books),
                &refs(&kobo_care),
                &[&eject],
            ],
            &sep,
        ),
    )?;
    let book_menu = Submenu::with_items(
        app,
        "Book",
        true,
        &join(&[&refs(&book_panels), &refs(&book_history)], &sep),
    )?;

    #[cfg(target_os = "macos")]
    let menu = {
        let services = PredefinedMenuItem::services(app, None)?;
        let hide = PredefinedMenuItem::hide(app, None)?;
        let hide_others = PredefinedMenuItem::hide_others(app, None)?;
        let show_all = PredefinedMenuItem::show_all(app, None)?;
        let quit = PredefinedMenuItem::quit(app, None)?;
        let app_menu = Submenu::with_items(
            app,
            "Parallax",
            true,
            &join(
                &[
                    &[&about_item, &updates_item],
                    &[&settings_item],
                    &[&services],
                    &[&hide, &hide_others, &show_all],
                    &[&quit],
                ],
                &sep,
            ),
        )?;

        let close = PredefinedMenuItem::close_window(app, None)?;
        let file_menu =
            Submenu::with_items(app, "File", true, &join(&[&refs(&file), &[&close]], &sep))?;

        let undo = PredefinedMenuItem::undo(app, None)?;
        let redo = PredefinedMenuItem::redo(app, None)?;
        let edit_menu = Submenu::with_items(
            app,
            "Edit",
            true,
            &join(
                &[
                    &[&undo, &redo],
                    &[&cut, &copy, &paste, &select_all],
                    &[&find, &find_inside],
                ],
                &sep,
            ),
        )?;

        let fullscreen = PredefinedMenuItem::fullscreen(app, None)?;
        let view_menu = Submenu::with_items(
            app,
            "View",
            true,
            &join(
                &[
                    &refs(&views),
                    &layout_items,
                    &refs(&text_size),
                    &[&fullscreen],
                ],
                &sep,
            ),
        )?;

        let minimize = PredefinedMenuItem::minimize(app, None)?;
        let zoom = PredefinedMenuItem::maximize(app, None)?;
        let front = PredefinedMenuItem::bring_all_to_front(app, None)?;
        let window_menu = Submenu::with_items(
            app,
            "Window",
            true,
            &join(&[&[&minimize, &zoom], &[&library_window], &[&front]], &sep),
        )?;
        let help_menu = Submenu::with_items(
            app,
            "Help",
            true,
            &join(
                &[&refs(&help[..1]), &refs(&help[1..4]), &refs(&help[4..])],
                &sep,
            ),
        )?;

        let menu = Menu::with_items(
            app,
            &[
                &app_menu,
                &file_menu,
                &edit_menu,
                &view_menu,
                &library_menu,
                &kobo_menu,
                &book_menu,
                &window_menu,
                &help_menu,
            ],
        )?;
        // macOS lists open windows in this menu and puts its search in Help.
        window_menu.set_as_windows_menu_for_nsapp()?;
        help_menu.set_as_help_menu_for_nsapp()?;
        menu
    };

    #[cfg(not(target_os = "macos"))]
    let menu = {
        let close_window = items.command(&CLOSE_WINDOW)?;
        let quit = items.command(&QUIT)?;
        let file_menu = Submenu::with_items(
            app,
            "File",
            true,
            &join(&[&refs(&file), &[&close_window], &[&quit]], &sep),
        )?;

        #[cfg(target_os = "windows")]
        let edit_menu = {
            let undo = PredefinedMenuItem::undo(app, None)?;
            let redo = PredefinedMenuItem::redo(app, None)?;
            Submenu::with_items(
                app,
                "Edit",
                true,
                &join(
                    &[
                        &[&undo, &redo],
                        &[&cut, &copy, &paste, &select_all],
                        &[&find, &find_inside],
                        &[&settings_item],
                    ],
                    &sep,
                ),
            )?
        };
        #[cfg(target_os = "linux")]
        let edit_menu = Submenu::with_items(
            app,
            "Edit",
            true,
            &[&find, &find_inside, &sep, &settings_item],
        )?;

        let fullscreen = items.command(&FULLSCREEN)?;
        let view_menu = Submenu::with_items(
            app,
            "View",
            true,
            &join(
                &[
                    &refs(&views),
                    &layout_items,
                    &refs(&text_size),
                    &[&fullscreen],
                ],
                &sep,
            ),
        )?;

        #[cfg(target_os = "windows")]
        let window_menu = {
            let minimize = PredefinedMenuItem::minimize(app, None)?;
            let zoom = PredefinedMenuItem::maximize(app, None)?;
            Submenu::with_items(
                app,
                "Window",
                true,
                &join(&[&[&minimize, &zoom], &[&library_window]], &sep),
            )?
        };
        #[cfg(not(target_os = "windows"))]
        let window_menu = Submenu::with_items(app, "Window", true, &[&library_window])?;

        let help_menu = Submenu::with_items(
            app,
            "Help",
            true,
            &join(
                &[
                    &refs(&help[..1]),
                    &refs(&help[1..4]),
                    &refs(&help[4..]),
                    &[&updates_item, &about_item],
                ],
                &sep,
            ),
        )?;

        Menu::with_items(
            app,
            &[
                &file_menu,
                &edit_menu,
                &view_menu,
                &library_menu,
                &kobo_menu,
                &book_menu,
                &window_menu,
                &help_menu,
            ],
        )?
    };

    let state = app.state::<MenuState>();
    let mut inner = state.lock();
    inner.items = items.built;
    inner.refresh();
    Ok(menu)
}

/// Opens a Help page from the main window, as its Help menu item does.
#[tauri::command]
pub fn open_help(app: AppHandle, page: &str) -> CmdResult<()> {
    match page {
        "devices" | "issue" | "releases" => {
            run(&app, &format!("help.{page}"));
            Ok(())
        }
        _ => Err(format!("unknown help page {page}")),
    }
}

fn open_url(app: &AppHandle, url: &str) {
    let _ = app.opener().open_url(url, None::<&str>);
}

fn focused_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(window) = app
        .webview_windows()
        .into_values()
        .find(|w| w.is_focused().unwrap_or(false))
    {
        return Some(window);
    }
    let front = app.state::<MenuState>().lock().front;
    front.and_then(|label| label.window(app))
}

#[allow(clippy::needless_pass_by_value)]
pub fn on_event(app: &AppHandle, event: MenuEvent) {
    run(app, event.id().as_ref());
}

/// Runs the menu command `id`, as choosing it in the menu does.
pub fn run(app: &AppHandle, id: &str) {
    let target = app
        .state::<MenuState>()
        .lock()
        .items
        .get(id)
        .map(|(t, _)| *t);
    match (id, target) {
        ("about", _) => {
            if let Err(error) = about::open_window(app) {
                eprintln!("Could not open About Parallax: {error}");
            }
        }
        ("updates.check", _) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                updates::check(&app, updates::Check::Manual).await;
            });
        }
        ("settings", _) => {
            let _ = settings::open_window(app);
        }
        ("window.library", _) => {
            let _ = show_library(app);
        }
        ("window.close", _) => {
            if let Some(window) = focused_window(app) {
                let _ = window.close();
            }
        }
        ("app.quit", _) => app.exit(0),
        ("view.fullscreen", _) => {
            if let Some(window) = focused_window(app)
                && let Ok(full) = window.is_fullscreen()
            {
                let _ = window.set_fullscreen(!full);
            }
        }
        ("help.guide", _) => open_url(app, &format!("{REPOSITORY}#readme")),
        ("help.devices", _) => {
            open_url(
                app,
                &format!("{REPOSITORY}/blob/main/docs/device-support.md"),
            );
        }
        ("help.releases", _) => open_url(app, &format!("{SITE}/download/#versions")),
        ("help.issue", _) => open_url(app, &format!("{REPOSITORY}/issues/new")),
        (_, Some(Reader)) => to_reader(app, id),
        (_, Some(Front)) => {
            let reader = app.state::<MenuState>().lock().reader_in_front();
            match reader {
                Some(_) => to_reader(app, id),
                None => to_main(app, id),
            }
        }
        (_, Some(Main)) => to_main(app, id),
        _ => {}
    }
}

fn to_main(app: &AppHandle, id: &str) {
    let _ = show_library(app);
    COMMAND.emit_to(app, WindowLabel::Main, &id.to_owned());
}

fn to_reader(app: &AppHandle, id: &str) {
    let label = app.state::<MenuState>().lock().reader_in_front();
    if let Some(label) = label {
        reader_events::push_command(app, label, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<&'static Command> {
        let commands = [
            FILE,
            VIEWS,
            LAYOUTS,
            SORT_ORDER,
            TEXT_SIZE,
            LIBRARY_TOOLS,
            LIBRARY_CHANGES,
            KOBO_SEND,
            KOBO_BOOKS,
            KOBO_CARE,
            BOOK_PANELS,
            BOOK_HISTORY,
            HELP,
        ]
        .into_iter()
        .flatten()
        .chain([
            &ABOUT,
            &CHECK_UPDATES,
            &SETTINGS,
            &FIND,
            &FIND_INSIDE,
            &EJECT,
            &LIBRARY_WINDOW,
        ]);
        #[cfg(not(target_os = "macos"))]
        let commands = commands.chain([&CLOSE_WINDOW, &QUIT, &FULLSCREEN]);
        commands.collect()
    }

    #[test]
    fn ids_and_shortcuts_are_unique() {
        let commands = all();
        let mut ids: Vec<_> = commands.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "an id is used twice");
        let mut keys: Vec<_> = commands.iter().filter_map(|c| c.accelerator).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count, "a shortcut is used twice");
    }

    #[test]
    fn readers_know_every_command_sent_to_them() {
        let sent: Vec<_> = all()
            .into_iter()
            .filter(|c| matches!(c.target, Reader | Front))
            .map(|c| c.id)
            .collect();
        let mut known = reader_events::COMMANDS.to_vec();
        let mut sent_sorted = sent.clone();
        known.sort_unstable();
        sent_sorted.sort_unstable();
        assert_eq!(sent_sorted, known);
    }

    #[test]
    fn book_commands_go_to_the_reader_in_front_only() {
        let mut inner = Inner::default();
        assert!(!inner.state("book.back", Reader).enabled);
        inner.front = WindowLabel::parse("reader-3");
        assert!(inner.state("book.back", Reader).enabled);
        // Find goes to the reader in front, whatever the main window says.
        assert!(inner.state("edit.find", Front).enabled);
        inner.front = Some(WindowLabel::Main);
        assert!(!inner.state("book.back", Reader).enabled);
        assert!(!inner.state("edit.find", Front).enabled);
        inner.main.insert(
            "edit.find".into(),
            ItemState {
                enabled: true,
                checked: None,
            },
        );
        assert!(inner.state("edit.find", Front).enabled);
    }

    #[test]
    fn only_a_reader_takes_book_commands() {
        let mut inner = Inner::default();
        for (label, reader) in [
            ("reader-3", true),
            // Not labels Parallax makes.
            ("reader-x", false),
            ("reader-", false),
            ("reader", false),
            ("Reader-3", false),
            ("main", false),
            ("settings", false),
        ] {
            inner.front = WindowLabel::parse(label);
            assert_eq!(inner.state("book.back", Reader).enabled, reader, "{label}");
        }
    }

    #[test]
    fn main_commands_follow_the_main_window() {
        let mut inner = Inner::default();
        assert!(
            !inner.state("kobo.eject", Main).enabled,
            "nothing reported yet"
        );
        inner.main.insert(
            "view.grid".into(),
            ItemState {
                enabled: true,
                checked: Some(true),
            },
        );
        assert_eq!(inner.state("view.grid", Main).checked, Some(true));
        assert!(inner.state("settings", App).enabled);
    }
}
