//! Send to Kindle by email: its settings and the command that sends.

use parallax_core::kindle::email::{self, EmailSettings};
use parallax_core::transfer::{Progress, SendOutcome};
use parallax_library::BookId;
use serde::{Deserialize, Serialize};
use tauri::{State, Webview};

use crate::blocking::blocking;
use crate::error::{CmdResult, err};
use crate::progress;
use crate::progress::ReportTo;
use crate::state::AppState;

/// Email settings for the Settings window, with whether a password is saved.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct EmailSettingsView {
    #[serde(flatten)]
    settings: EmailSettings,
    password_saved: bool,
}

#[tauri::command]
pub async fn kindle_email_settings(state: State<'_, AppState>) -> CmdResult<EmailSettingsView> {
    let library = state.library.clone();
    blocking(move || {
        let settings = EmailSettings::load(&library.lock());
        // The keychain can wait for you to unlock it.
        Ok(EmailSettingsView {
            password_saved: email::has_password(settings.user.trim()),
            settings,
        })
    })
    .await
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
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
    let library = state.library.clone();
    blocking(move || {
        let old_user = {
            let lib = library.lock();
            let old_user = EmailSettings::load(&lib).user;
            update.settings.save(&lib).map_err(err)?;
            old_user
        };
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
    progress: ReportTo<Progress>,
    state: State<'_, AppState>,
    ids: Vec<BookId>,
) -> CmdResult<Vec<SendOutcome<email::BookError>>> {
    let progress = progress.open(webview);
    let mut library = state.library.clone();
    blocking(move || {
        let settings = EmailSettings::load(&library.lock());
        email::send_books(&mut library, &settings, &ids, |event| {
            progress::send(progress.as_ref(), event);
        })
        .map_err(err)
    })
    .await
}
