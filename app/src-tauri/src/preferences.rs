//! Saving settings and telling open windows. What each setting may hold and
//! how it's treated is in [`parallax_core::settings`]. Anything here that saves
//! waits for the library, so call it from [`blocking`](crate::blocking::blocking).

use std::collections::BTreeMap;

use parallax_core::settings::{
    self, AppTheme, READER, ReaderSettings, SETTINGS, Setting, SettingError, THEME,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::app_windows::WindowLabel;
use crate::error::{CmdResult, err};
use crate::events::Event;
use crate::state::AppState;
use crate::{reader_events, theme};

/// The event main and Settings windows get when a setting changes.
pub const CHANGED: Event<Changed> = Event::new("setting-changed");
/// The event the Settings window gets when the reader's appearance changes.
pub const READER_CHANGED: Event<ReaderSettings> = Event::new("reader-settings-changed");

/// A setting's new value.
#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct Changed {
    key: String,
    value: Option<String>,
}

/// The windows that may hear about settings: never a reader.
const TRUSTED: [WindowLabel; 2] = [WindowLabel::Main, WindowLabel::Settings];

/// Tells the main and Settings windows, and sends theme changes to About and readers.
fn announce(app: &AppHandle, key: &str, value: Option<&str>) {
    let changed = Changed {
        key: key.to_owned(),
        value: value.map(str::to_owned),
    };
    for label in TRUSTED {
        CHANGED.emit_to(app, label, &changed);
    }
    if key == THEME.key {
        let theme = AppTheme::from_saved(value);
        theme::apply(app, theme);
        theme::push(app, theme);
    }
}

/// The setting called `key`, unless it's the reader's appearance: that has its
/// own commands, which also show it in open readers.
pub fn generic(key: &str) -> CmdResult<&'static Setting> {
    match settings::find(key) {
        Ok(setting) if setting.key == READER.key => Err(SettingError::Unknown(key.to_owned())),
        found => found,
    }
    .map_err(err)
}

/// Every setting [`generic`] finds.
pub fn generics() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|setting| setting.key != READER.key)
}

/// Checks and saves a setting, and tells the windows that follow settings.
pub fn store(app: &AppHandle, key: &str, value: Option<String>) -> CmdResult<()> {
    let setting = generic(key)?;
    let value = setting.check(value).map_err(err)?;
    app.state::<AppState>()
        .library
        .lock()
        .set_setting(key, value.as_deref())
        .map_err(err)?;
    announce(app, key, setting.visible(value).as_deref());
    Ok(())
}

/// Puts every preference but the backup policy back to its default: the
/// reader's appearance too. Credentials stay.
pub fn reset(app: &AppHandle) -> CmdResult<()> {
    {
        let state = app.state::<AppState>();
        let lib = state.library.lock();
        for setting in generics().filter(|setting| setting.reset) {
            lib.set_setting(setting.key, None).map_err(err)?;
        }
    }
    for setting in generics().filter(|setting| setting.reset) {
        announce(app, setting.key, None);
    }
    store_reader(app, &ReaderSettings::default(), None)
}

/// Uses settings from an exported archive, each checked as if you'd chosen
/// it. Ones this version doesn't know or can't take are skipped; the rest
/// replace yours. Returns how many were used.
pub fn apply_portable(app: &AppHandle, settings: BTreeMap<String, String>) -> usize {
    let mut used = 0;
    for (key, value) in settings {
        if !settings::find(&key).is_ok_and(|setting| setting.exported) {
            continue;
        }
        if key == READER.key {
            if let Ok(reader) = serde_json::from_str::<ReaderSettings>(&value)
                && store_reader(app, &reader, None).is_ok()
            {
                used += 1;
            }
        } else if store(app, &key, Some(value)).is_ok() {
            used += 1;
        }
    }
    used
}

/// Saves the reader appearance and shows it in every reader but `from`, and
/// in the Settings window.
pub fn store_reader(
    app: &AppHandle,
    settings: &ReaderSettings,
    from: Option<&str>,
) -> CmdResult<()> {
    settings.check().map_err(err)?;
    let json = serde_json::to_string(settings).map_err(err)?;
    app.state::<AppState>()
        .library
        .lock()
        .set_setting(READER.key, Some(&json))
        .map_err(err)?;
    READER_CHANGED.emit_to(app, WindowLabel::Settings, settings);
    reader_events::push_settings(app, &json, from);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_appearance_has_its_own_commands() {
        assert_eq!(generic(READER.key).unwrap_err(), "unknown setting reader");
        assert!(generics().all(|setting| generic(setting.key).is_ok()));
        assert_eq!(generics().count(), SETTINGS.len() - 1);
    }
}
