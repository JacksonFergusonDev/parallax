use parallax_core::settings::AppTheme;
use serde::Serialize;
use tauri::{AppHandle, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

use crate::app_windows::WindowLabel;
use crate::error::{CmdResult, err};
use crate::state::AppState;

pub const REPOSITORY: &str = "https://github.com/JacksonFergusonDev/parallax";

pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = WindowLabel::About.window(app) {
        if window.is_visible()? {
            window.set_focus()?;
        }
        return Ok(());
    }
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    let window = WebviewWindowBuilder::new(
        app,
        WindowLabel::About.to_string(),
        WebviewUrl::App("about.html".into()),
    )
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

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct AboutInfo {
    version: String,
    theme: AppTheme,
}

#[tauri::command]
pub async fn about_info(app: AppHandle, state: State<'_, AppState>) -> CmdResult<AboutInfo> {
    let version = app.package_info().version.to_string();
    state
        .library
        .run_blocking(|lib| {
            let theme = AppTheme::saved(lib);
            Ok(AboutInfo { version, theme })
        })
        .await
}

#[tauri::command]
pub fn about_open_repository(app: AppHandle) -> CmdResult<()> {
    app.opener().open_url(REPOSITORY, None::<&str>).map_err(err)
}
