//! Putting the app's theme on its windows.

use parallax_core::settings::AppTheme;
use tauri::AppHandle;

use crate::app_windows::WindowLabel;
use crate::events::Event;
use crate::reader_events;

/// The event About gets when the theme changes.
pub const CHANGED: Event<AppTheme> = Event::new("app-theme-changed");

/// The window appearance macOS draws title bars and controls in, which
/// is also what `prefers-color-scheme` reports to every window.
#[cfg(not(target_os = "linux"))]
fn native(theme: AppTheme) -> Option<tauri::Theme> {
    match theme {
        AppTheme::Light | AppTheme::Sepia | AppTheme::Mist => Some(tauri::Theme::Light),
        AppTheme::Dark | AppTheme::Pine | AppTheme::Dusk => Some(tauri::Theme::Dark),
        AppTheme::System | AppTheme::Contrast => None,
    }
}

/// Puts the saved theme on the app's windows. Leave GTK's native theme to
/// the desktop so switching back to System follows the live OS preference.
pub fn apply(app: &AppHandle, theme: AppTheme) {
    #[cfg(not(target_os = "linux"))]
    app.set_theme(native(theme));
    #[cfg(target_os = "linux")]
    let _ = (app, theme);
}

/// Tells About and open readers the theme changed.
pub fn push(app: &AppHandle, theme: AppTheme) {
    CHANGED.emit_to(app, WindowLabel::About, &theme);
    reader_events::push_app_theme(app, theme);
}

// Linux leaves the native appearance to the desktop, so `native` is only
// defined elsewhere.
#[cfg(all(test, not(target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn themes_set_the_native_appearance() {
        assert_eq!(native(AppTheme::Sepia), Some(tauri::Theme::Light));
        assert_eq!(native(AppTheme::Dark), Some(tauri::Theme::Dark));
        assert_eq!(native(AppTheme::Contrast), None);
    }
}
