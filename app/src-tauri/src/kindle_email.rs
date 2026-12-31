//! Send to Kindle by email: its settings and the command that sends.

use parallax_core::kindle::email::{self, EmailSettings};
use parallax_core::transfer::{Progress, SendOutcome};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, JavaScriptChannelId};
use tauri::{State, Webview};

use crate::error::{CmdResult, err};
use crate::progress;
use crate::state::AppState;

/// Email settings for the Settings window, with whether a password is saved.
#[derive(Serialize)]
pub struct EmailSettingsView {
    #[serde(flatten)]
    settings: EmailSettings,
    password_saved: bool,
}

#[tauri::command]
pub fn kindle_email_settings(state: State<AppState>) -> EmailSettingsView {
    let settings = EmailSettings::load(&state.library.lock());
    EmailSettingsView {
        password_saved: email::has_password(settings.user.trim()),
        settings,
    }
}

#[derive(Deserialize)]
pub struct EmailSettingsUpdate {
    #[serde(flatten)]
    settings: EmailSettings,
    /// A new password; `None` keeps the saved one, empty removes it.
    password: Option<String>,
}

#[tauri::command]
pub async fn kindle_email_settings_set(
    state: State<'_, AppState>,
    update: EmailSettingsUpdate,
) -> CmdResult<()> {
    state
        .library
        .run_blocking(move |lib| {
            let old_user = EmailSettings::load(lib).user;
            update.settings.save(lib).map_err(err)?;
            let user = update.settings.user.trim().to_owned();
            if let Some(password) = update.password {
                email::set_password(&user, &password).map_err(err)?;
            }
            // The password belongs to the old account name; don't leave it behind.
            if !old_user.trim().is_empty() && old_user.trim() != user {
                let _ = email::set_password(old_user.trim(), "");
            }
            Ok(())
        })
        .await
}

/// Emails library books to the Kindle address in Settings.
#[tauri::command]
pub async fn kindle_email_send(
    webview: Webview,
    progress: Option<JavaScriptChannelId>,
    state: State<'_, AppState>,
    ids: Vec<i64>,
) -> CmdResult<Vec<SendOutcome<email::BookError>>> {
    let progress: Option<Channel<Progress>> = progress.map(|id| id.channel_on(webview));
    state
        .library
        .run_blocking(move |lib| {
            let settings = EmailSettings::load(lib);
            email::send_books(lib, &settings, &ids, |event| {
                progress::send(progress.as_ref(), event);
            })
            .map_err(err)
        })
        .await
}
