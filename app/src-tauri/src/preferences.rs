//! Saving settings and telling open windows. What each setting may hold and
//! how it's treated is in [`parallax_core::settings`].

use std::collections::BTreeMap;
use std::sync::PoisonError;

use parallax_core::settings::{
    self, AppTheme, READER, ReaderSettings, SETTINGS, Setting, SettingError, THEME,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget};

use crate::{AppState, CmdResult, err, reader_events, theme, windows};

/// The event main and Settings windows get when a setting changes.
const CHANGED: &str = "setting-changed";

/// The windows that may hear about settings: never a reader.
const TRUSTED: [&str; 2] = [windows::MAIN, windows::SETTINGS];

/// Tells the main and Settings windows, and sends theme changes to About and readers.
fn announce(app: &AppHandle, key: &str, value: Option<&str>) {
    #[derive(Clone, Serialize)]
    struct Changed<'a> {
        key: &'a str,
        value: Option<&'a str>,
    }
    for label in TRUSTED {
        let _ = app.emit_to(
            EventTarget::webview_window(label),
            CHANGED,
            Changed { key, value },
        );
    }
    if key == THEME {
        let theme = AppTheme::parse(value);
        theme::apply(app, theme);
        theme::push(app, theme);
    }
}

/// The setting called `key`, unless it's the reader's appearance: that has its
/// own commands, which also show it in open readers.
pub fn generic(key: &str) -> CmdResult<&'static Setting> {
    match settings::find(key) {
        Ok(setting) if setting.key == READER => Err(SettingError::Unknown(key.to_owned())),
        found => found,
    }
    .map_err(err)
}

/// Every setting [`generic`] finds.
pub fn generics() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|setting| setting.key != READER)
}

/// Checks and saves a setting, and tells the windows that follow settings.
pub fn store(app: &AppHandle, state: &AppState, key: &str, value: Option<String>) -> CmdResult<()> {
    let setting = generic(key)?;
    let value = setting.check(value).map_err(err)?;
    state
        .library()
        .set_setting(key, value.as_deref())
        .map_err(err)?;
    announce(app, key, setting.visible(value).as_deref());
    Ok(())
}

/// Puts every preference but the backup policy back to its default: the
/// reader's appearance too. Credentials stay.
pub async fn reset(app: &AppHandle, state: &AppState) -> CmdResult<()> {
    {
        let lib = state.library();
        for setting in generics().filter(|setting| setting.reset) {
            lib.set_setting(setting.key, None).map_err(err)?;
        }
    }
    for setting in generics().filter(|setting| setting.reset) {
        announce(app, setting.key, None);
    }
    store_reader(app, state, ReaderSettings::default(), None).await
}

/// Uses settings from an exported archive, each checked as if you'd chosen
/// it. Ones this version doesn't know or can't take are skipped; the rest
/// replace yours. Returns how many were used.
pub async fn apply_portable(
    app: &AppHandle,
    state: &AppState,
    settings: BTreeMap<String, String>,
) -> CmdResult<usize> {
    let mut used = 0;
    for (key, value) in settings {
        if !settings::find(&key).is_ok_and(|setting| setting.exported) {
            continue;
        }
        if key == READER {
            if let Ok(reader) = serde_json::from_str::<ReaderSettings>(&value)
                && store_reader(app, state, reader, None).await.is_ok()
            {
                used += 1;
            }
        } else if store(app, state, &key, Some(value)).is_ok() {
            used += 1;
        }
    }
    Ok(used)
}

/// Saves the reader appearance and shows it in every reader but `from`, and
/// in the Settings window.
pub async fn store_reader(
    app: &AppHandle,
    state: &AppState,
    settings: ReaderSettings,
    from: Option<&str>,
) -> CmdResult<()> {
    settings.check().map_err(err)?;
    let library = state.library.clone();
    let json = serde_json::to_string(&settings).map_err(err)?;
    let saved = json.clone();
    tauri::async_runtime::spawn_blocking(move || {
        library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_setting(READER, Some(&saved))
            .map_err(err)
    })
    .await
    .map_err(err)??;
    let _ = app.emit_to(
        EventTarget::webview_window(windows::SETTINGS),
        "reader-settings-changed",
        &settings,
    );
    reader_events::push_settings(app, &json, from);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_appearance_has_its_own_commands() {
        assert_eq!(generic(READER).unwrap_err(), "unknown setting reader");
        assert!(generics().all(|setting| generic(setting.key).is_ok()));
        assert_eq!(generics().count(), SETTINGS.len() - 1);
    }
}
