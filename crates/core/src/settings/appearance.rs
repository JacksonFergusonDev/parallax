//! What the app and its reader look like. A window can only show what these
//! types allow, whichever program saved it.

use parallax_library::Library;
use parallax_types::text_enum;
use serde::{Deserialize, Serialize};

use super::{READER, SettingError, THEME};

/// The whole app's appearance. Readers follow it unless they choose otherwise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum AppTheme {
    /// Light or dark as macOS is.
    #[default]
    System,
    Light,
    Dark,
    Sepia,
    Mist,
    Pine,
    Dusk,
    /// Stronger text and borders, light or dark as macOS is.
    Contrast,
}

// `system` is what no value means, so the setting doesn't take it.
text_enum!(AppTheme {
    System = "system",
    Light = "light",
    Dark = "dark",
    Sepia = "sepia",
    Mist = "mist",
    Pine = "pine",
    Dusk = "dusk",
    Contrast = "contrast",
});

impl AppTheme {
    /// The theme a saved value means: the system's if there's none, or one
    /// this version doesn't know.
    pub fn from_saved(value: Option<&str>) -> Self {
        value.and_then(Self::parse).unwrap_or_default()
    }

    /// The saved theme.
    pub fn saved(library: &Library) -> Self {
        THEME.get(library).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
enum Theme {
    /// As the app is.
    Auto,
    Light,
    Sepia,
    Mist,
    Pine,
    Dusk,
    Dark,
    Contrast,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
enum Flow {
    #[default]
    Paginated,
    Scrolled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
enum Measure {
    Narrow,
    #[default]
    Medium,
    Wide,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
enum Spread {
    /// Two pages side by side when the window is wide enough.
    #[default]
    Auto,
    Single,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
enum Spacing {
    /// The publisher's line height.
    #[default]
    Book,
    Relaxed,
    Loose,
}

/// Each field falls back to its default, so settings saved by an older build
/// still load. Unknown values are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "camelCase", default)]
pub struct ReaderSettings {
    /// Percent of the book's own text size.
    font_size: u16,
    theme: Theme,
    flow: Flow,
    /// How long a line may get.
    width: Measure,
    margins: Measure,
    spread: Spread,
    spacing: Spacing,
    /// Read-aloud speed, as a percent of normal.
    speech_rate: u16,
    /// The system voice to read aloud with, by its URI; `None` for the default.
    voice: Option<String>,
}

impl Default for ReaderSettings {
    fn default() -> Self {
        Self {
            font_size: 100,
            theme: Theme::Auto,
            flow: Flow::default(),
            width: Measure::default(),
            margins: Measure::default(),
            spread: Spread::default(),
            spacing: Spacing::default(),
            speech_rate: 100,
            voice: None,
        }
    }
}

const FONT_SIZES: std::ops::RangeInclusive<u16> = 80..=200;
const SPEECH_RATES: std::ops::RangeInclusive<u16> = 50..=300;
const MAX_VOICE: usize = 512;

impl ReaderSettings {
    /// Whether every part is one the reader offers.
    pub fn check(&self) -> Result<(), SettingError> {
        let fits = FONT_SIZES.contains(&self.font_size)
            && SPEECH_RATES.contains(&self.speech_rate)
            && self.voice.as_ref().is_none_or(|v| v.len() <= MAX_VOICE);
        if fits {
            Ok(())
        } else {
            Err(SettingError::ReaderOutOfRange)
        }
    }

    /// The saved reader appearance, or the default.
    pub fn saved(library: &Library) -> Self {
        READER.get(library)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parallax_types::TextEnum;

    use crate::settings::Allowed;

    #[test]
    fn every_theme_setting_is_a_theme() {
        let Allowed::OneOf(themes) = THEME.setting().allowed else {
            panic!("the theme is a choice");
        };
        assert_eq!(themes, &AppTheme::TEXTS[1..]);
        for theme in AppTheme::ALL {
            assert_eq!(serde_json::to_value(theme).unwrap(), theme.as_str());
        }
    }

    #[test]
    fn no_saved_theme_follows_the_system() {
        assert_eq!(AppTheme::from_saved(None), AppTheme::System);
    }

    #[test]
    fn settings_reject_anything_unexpected() {
        assert!(
            serde_json::from_str::<ReaderSettings>(r#"{"fontSize":120,"theme":"dark"}"#).is_ok()
        );
        assert!(serde_json::from_str::<ReaderSettings>(r#"{"fontSize":120,"theme":"x"}"#).is_err());
        assert!(serde_json::from_str::<ReaderSettings>(r#"{"flow":"sideways"}"#).is_err());
    }

    #[test]
    fn settings_from_an_older_build_still_load() {
        let old: ReaderSettings =
            serde_json::from_str(r#"{"fontSize":120,"theme":"dark"}"#).unwrap();
        assert_eq!(old.font_size, 120);
        assert_eq!(old.flow, Flow::Paginated);
        assert_eq!(old.width, Measure::Medium);
        assert_eq!(old.speech_rate, 100);
        assert_eq!(old.voice, None);
        let all = r#"{"fontSize":90,"theme":"contrast","flow":"scrolled","width":"wide","margins":"narrow","spread":"single","spacing":"loose","speechRate":125,"voice":"com.apple.voice.Ava"}"#;
        let new: ReaderSettings = serde_json::from_str(all).unwrap();
        assert_eq!(serde_json::to_string(&new).unwrap(), all);
    }

    #[test]
    fn settings_out_of_range_are_refused() {
        let with = |json: &str| {
            serde_json::from_str::<ReaderSettings>(json)
                .unwrap()
                .check()
        };
        assert!(with("{}").is_ok());
        assert!(with(r#"{"fontSize":1000}"#).is_err());
        assert!(with(r#"{"speechRate":0}"#).is_err());
        assert!(with(&format!(r#"{{"voice":"{}"}}"#, "v".repeat(600))).is_err());
    }
}
