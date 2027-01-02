//! The app's windows: their labels, and showing the ones that other modules
//! bring forward.

use std::fmt;

use parallax_library::BookId;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

use crate::error::{CmdResult, err};

/// Which window something is about. The files in `capabilities/` name the same
/// labels, and give readers theirs by the pattern `reader-*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowLabel {
    /// The library.
    Main,
    Settings,
    About,
    /// The window reading this book.
    Reader(BookId),
}

const MAIN: &str = "main";
const SETTINGS: &str = "settings";
const ABOUT: &str = "about";
/// A reader's label is this and its book's id.
const READER_PREFIX: &str = "reader-";

impl WindowLabel {
    /// The window labelled `label`, or `None` for one Parallax doesn't make,
    /// which includes `reader-` with anything but a book's id after it.
    pub fn parse(label: &str) -> Option<Self> {
        match label {
            MAIN => Some(Self::Main),
            SETTINGS => Some(Self::Settings),
            ABOUT => Some(Self::About),
            _ => label
                .strip_prefix(READER_PREFIX)
                .and_then(|id| id.parse().ok())
                .map(Self::Reader),
        }
    }

    pub fn is_reader(self) -> bool {
        matches!(self, Self::Reader(_))
    }

    /// The window, if it's open.
    pub fn window<R: Runtime>(self, app: &impl Manager<R>) -> Option<WebviewWindow<R>> {
        app.get_webview_window(&self.to_string())
    }
}

impl fmt::Display for WindowLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Main => f.write_str(MAIN),
            Self::Settings => f.write_str(SETTINGS),
            Self::About => f.write_str(ABOUT),
            Self::Reader(book) => write!(f, "{READER_PREFIX}{book}"),
        }
    }
}

/// The app's own pages call this once their first layout is ready.
#[tauri::command]
pub fn show_window(window: tauri::WebviewWindow) -> CmdResult<()> {
    window.show().and_then(|()| window.set_focus()).map_err(err)
}

/// Brings the main window forward, making it again if it was closed.
pub fn show_library<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(window) = WindowLabel::Main.window(app) {
        window.unminimize()?;
        // A window still loading shows itself once its library is ready.
        if window.is_visible()? {
            window.set_focus()?;
        }
        return Ok(());
    }
    let main = WindowLabel::Main.to_string();
    if let Some(config) = app.config().app.windows.iter().find(|w| w.label == main) {
        WebviewWindowBuilder::from_config(app, config)?.build()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [WindowLabel; 4] = [
        WindowLabel::Main,
        WindowLabel::Settings,
        WindowLabel::About,
        WindowLabel::Reader(BookId::new(42)),
    ];

    #[test]
    fn labels_are_printed_and_read_back() {
        assert_eq!(
            ALL.map(|label| label.to_string()),
            ["main", "settings", "about", "reader-42"]
        );
        for label in ALL {
            assert_eq!(WindowLabel::parse(&label.to_string()), Some(label));
        }
        for other in [
            "", "Main", "main ", "reader", "reader-", "reader-x", "reader-*",
        ] {
            assert_eq!(WindowLabel::parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn capabilities_and_the_configuration_name_only_these_windows() {
        let named = |json: &str, pointer: &str| {
            let json: serde_json::Value = serde_json::from_str(json).unwrap();
            json.pointer(pointer).unwrap().as_array().unwrap().clone()
        };
        let known = |label: &str| {
            label == format!("{READER_PREFIX}*")
                || WindowLabel::parse(label).is_some_and(|label| !label.is_reader())
        };
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities");
        let mut files = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            for label in named(&text, "/windows") {
                assert!(known(label.as_str().unwrap()), "{label}");
            }
            files += 1;
        }
        assert!(files >= 3);
        for window in named(include_str!("../tauri.conf.json"), "/app/windows") {
            // A window without a label is the main one.
            let label = window.get("label").map_or(MAIN, |l| l.as_str().unwrap());
            assert!(known(label), "{label}");
        }
    }
}
