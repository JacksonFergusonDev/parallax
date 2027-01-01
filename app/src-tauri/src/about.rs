use parallax_core::settings::AppTheme;
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

use crate::{AppState, CmdResult, err, menu::REPOSITORY};

pub const LABEL: &str = "about";

pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        if window.is_visible()? {
            window.set_focus()?;
        }
        return Ok(());
    }
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("about.html".into()))
        .title("About Parallax")
        .inner_size(480.0, 430.0)
        .center()
        .resizable(false)
        .minimizable(false)
        .maximizable(false)
        .visible(false)
        .build()?;
    #[cfg(not(target_os = "macos"))]
    let _ = window.remove_menu();
    Ok(())
}

pub fn push_theme(app: &AppHandle, theme: AppTheme) {
    let _ = app.emit_to(
        EventTarget::webview_window(LABEL),
        "app-theme-changed",
        theme,
    );
}

#[derive(Serialize)]
pub struct AboutInfo {
    version: String,
    theme: AppTheme,
}

#[tauri::command]
pub fn about_info(app: AppHandle, state: State<AppState>) -> AboutInfo {
    AboutInfo {
        version: app.package_info().version.to_string(),
        theme: AppTheme::saved(&state.library()),
    }
}

#[tauri::command]
pub fn about_open_repository(app: AppHandle) -> CmdResult<()> {
    app.opener().open_url(REPOSITORY, None::<&str>).map_err(err)
}
