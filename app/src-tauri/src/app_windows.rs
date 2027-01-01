//! The app's windows: their labels, and showing the ones that other modules
//! bring forward.

use tauri::{AppHandle, Manager, Runtime, WebviewWindowBuilder};

use crate::error::{CmdResult, err};

pub const MAIN: &str = "main";
pub const SETTINGS: &str = "settings";
pub const ABOUT: &str = "about";
/// A reader's label is this and its book's id.
pub const READER_PREFIX: &str = "reader-";

/// The app's own pages call this once their first layout is ready.
#[tauri::command]
pub fn show_window(window: tauri::WebviewWindow) -> CmdResult<()> {
    window.show().and_then(|()| window.set_focus()).map_err(err)
}

/// Brings the main window forward, making it again if it was closed.
pub fn show_library<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(MAIN) {
        window.unminimize()?;
        // A window still loading shows itself once its library is ready.
        if window.is_visible()? {
            window.set_focus()?;
        }
        return Ok(());
    }
    if let Some(config) = app.config().app.windows.iter().find(|w| w.label == MAIN) {
        WebviewWindowBuilder::from_config(app, config)?.build()?;
    }
    Ok(())
}
