//! The kinds of setting. A key of each kind reads as its own type, and gives
//! [`Setting`] what [`SETTINGS`](super::SETTINGS) says about it. Only the
//! settings module can make one.

use std::marker::PhantomData;
use std::str::FromStr;

use parallax_library::{Library, Result};
use parallax_types::{OnOff, TextEnum};

use super::{Allowed, ReaderSettings, Setting};

/// Who may see a setting, and what clears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Reset clears it and exports carry it.
    Preference,
    /// Your own work: exports carry it and Reset leaves it.
    Data,
    /// A preference about this computer, which Reset clears but exports don't
    /// carry.
    Local,
    /// Kept for this library, such as an account or what's been dismissed:
    /// Reset leaves it and exports don't carry it.
    Kept,
    /// [`Kept`](Self::Kept), and it can be replaced but never shown.
    Secret,
}

impl Scope {
    const fn setting(self, key: &'static str, allowed: Allowed) -> Setting {
        Setting {
            key,
            allowed,
            reset: matches!(self, Self::Preference | Self::Local),
            exported: matches!(self, Self::Preference | Self::Data),
            secret: matches!(self, Self::Secret),
        }
    }
}

/// The saved text; an unreadable setting is its default.
fn saved(library: &Library, key: &str) -> Option<String> {
    library.setting(key).ok().flatten()
}

/// A setting that's on or off.
#[derive(Debug, Clone, Copy)]
pub struct Switch {
    pub key: &'static str,
    saves: Saves,
    scope: Scope,
}

/// Which values a switch is saved with.
#[derive(Debug, Clone, Copy)]
enum Saves {
    /// On unless it's `off`.
    Off,
    /// Off unless it's `on`.
    On,
    /// Either; no value means `default`.
    Either { default: bool },
}

impl Switch {
    pub(super) const fn on_unless_off(key: &'static str, scope: Scope) -> Self {
        let saves = Saves::Off;
        Self { key, saves, scope }
    }

    pub(super) const fn off_unless_on(key: &'static str, scope: Scope) -> Self {
        let saves = Saves::On;
        Self { key, saves, scope }
    }

    pub(super) const fn on_or_off(key: &'static str, default: bool, scope: Scope) -> Self {
        let saves = Saves::Either { default };
        Self { key, saves, scope }
    }

    pub(super) const fn setting(self) -> Setting {
        let allowed = match self.saves {
            Saves::Off => Allowed::OnUnlessOff,
            Saves::On => Allowed::OffUnlessOn,
            Saves::Either { default } => Allowed::OnOrOff { default },
        };
        self.scope.setting(self.key, allowed)
    }

    /// A switch saved with one value only leaves its default for that value,
    /// so an unexpected value is the default too.
    fn means(self, value: Option<&str>) -> bool {
        let value_is = |wanted: OnOff| value == Some(wanted.as_str());
        match self.saves {
            Saves::Off => !value_is(OnOff::Off),
            Saves::On => value_is(OnOff::On),
            // As `parallax_search` reads its own setting.
            Saves::Either { default } => value.map_or(default, |_| value_is(OnOff::On)),
        }
    }

    /// Whether it's on; an unreadable setting is its default.
    pub fn is_on(self, library: &Library) -> bool {
        self.means(saved(library, self.key).as_deref())
    }

    /// [`is_on`](Self::is_on), for work that should stop rather than carry on
    /// with the default when the library can't be read.
    pub fn try_is_on(self, library: &Library) -> Result<bool> {
        Ok(self.means(library.setting(self.key)?.as_deref()))
    }
}

/// A setting that holds one of `T`'s values.
#[derive(Debug, Clone, Copy)]
pub struct Choice<T> {
    pub key: &'static str,
    values: &'static [&'static str],
    scope: Scope,
    kind: PhantomData<T>,
}

impl<T: TextEnum> Choice<T> {
    pub(super) const fn new(key: &'static str, scope: Scope) -> Self {
        Self {
            key,
            values: T::TEXTS,
            scope,
            kind: PhantomData,
        }
    }

    /// Any of `T` but the first, which is what no value means and isn't saved.
    pub(super) const fn without_first(key: &'static str, scope: Scope) -> Self {
        Self {
            values: T::TEXTS.split_at(1).1,
            ..Self::new(key, scope)
        }
    }

    pub(super) const fn setting(self) -> Setting {
        self.scope.setting(self.key, Allowed::OneOf(self.values))
    }

    /// The saved value; `None`, for the default, if there's none, it isn't one
    /// of these or it can't be read.
    pub fn get(self, library: &Library) -> Option<T> {
        T::from_text(&saved(library, self.key)?)
    }

    /// [`get`](Self::get), but failing if the library can't be read.
    pub fn try_get(self, library: &Library) -> Result<Option<T>> {
        Ok(library.setting(self.key)?.as_deref().and_then(T::from_text))
    }
}

/// A setting that holds a number, read as `N`.
#[derive(Debug, Clone, Copy)]
pub struct Number<N> {
    pub key: &'static str,
    allowed: Allowed,
    scope: Scope,
    kind: PhantomData<N>,
}

impl<N: FromStr> Number<N> {
    /// A whole number from `min` to `max`.
    pub(super) const fn range(key: &'static str, min: i64, max: i64, scope: Scope) -> Self {
        Self {
            key,
            allowed: Allowed::Integer(min, max),
            scope,
            kind: PhantomData,
        }
    }

    /// One of the numbers written in `values`.
    pub(super) const fn one_of(
        key: &'static str,
        values: &'static [&'static str],
        scope: Scope,
    ) -> Self {
        Self {
            key,
            allowed: Allowed::OneOf(values),
            scope,
            kind: PhantomData,
        }
    }

    pub(super) const fn setting(&self) -> Setting {
        self.scope.setting(self.key, self.allowed)
    }

    /// The saved number, if it is one, whether or not it could be chosen.
    pub fn get(&self, library: &Library) -> Option<N> {
        saved(library, self.key)?.parse().ok()
    }

    /// [`get`](Self::get), but failing if the library can't be read.
    pub fn try_get(&self, library: &Library) -> Result<Option<N>> {
        Ok(library.setting(self.key)?.and_then(|v| v.parse().ok()))
    }
}

/// A setting that holds free text.
#[derive(Debug, Clone, Copy)]
pub struct Text {
    pub key: &'static str,
    max: usize,
    scope: Scope,
}

impl Text {
    /// Up to `max` characters.
    pub(super) const fn new(key: &'static str, max: usize, scope: Scope) -> Self {
        Self { key, max, scope }
    }

    pub(super) const fn setting(self) -> Setting {
        self.scope.setting(self.key, Allowed::Text(self.max))
    }

    /// The saved text, if there is any and it can be read.
    pub fn get(self, library: &Library) -> Option<String> {
        saved(library, self.key)
    }
}

/// The setting that holds [`ReaderSettings`] as JSON.
#[derive(Debug, Clone, Copy)]
pub struct Reader {
    pub key: &'static str,
    scope: Scope,
}

impl Reader {
    pub(super) const fn new(key: &'static str, scope: Scope) -> Self {
        Self { key, scope }
    }

    pub(super) const fn setting(self) -> Setting {
        self.scope.setting(self.key, Allowed::Reader)
    }

    /// The saved appearance, or the default.
    pub fn get(self, library: &Library) -> ReaderSettings {
        saved(library, self.key)
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }
}
