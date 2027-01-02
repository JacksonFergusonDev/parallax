//! What the app tells open readers: menu commands and changed settings.
//! Readers can't listen for events (a book could too), so these run a script
//! in the window that raises a DOM event.

use parallax_core::settings::AppTheme;
use tauri::{AppHandle, Manager};

use crate::app_windows::WindowLabel;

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
pub fn push_command(app: &AppHandle, label: WindowLabel, command: &str) {
    if !COMMANDS.contains(&command) || !label.is_reader() {
        return;
    }
    if let Some(window) = label.window(app) {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('parallax-command', {{ detail: '{command}' }}))"
        ));
    }
}

/// Tells open readers the app's theme changed.
pub fn push_app_theme(app: &AppHandle, theme: AppTheme) {
    if let Ok(json) = serde_json::to_string(&theme) {
        push(app, "appTheme", &json, None);
    }
}

/// Tells open readers but `from` that their appearance changed.
pub fn push_settings(app: &AppHandle, json: &str, from: Option<&str>) {
    push(app, "settings", json, from);
}

/// Sends every reader but `except` `{ [name]: json }`. `json` is serialised from a typed
/// value, so it is data and nothing else.
fn push(app: &AppHandle, name: &str, json: &str, except: Option<&str>) {
    let script = format!(
        "window.dispatchEvent(new CustomEvent('parallax-settings', {{ detail: {{ {name}: {json} }} }}))"
    );
    for (label, window) in app.webview_windows() {
        let reader = WindowLabel::parse(&label).is_some_and(WindowLabel::is_reader);
        if reader && Some(label.as_str()) != except {
            let _ = window.eval(&script);
        }
    }
}
