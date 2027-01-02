//! What the app tells its windows without being asked. Readers can't listen for
//! these; see [`reader_events`](crate::reader_events).

use std::marker::PhantomData;

use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget};

use crate::app_windows::WindowLabel;

/// An event and the payload `T` it carries. Each is declared beside what raises
/// it and listed in `bindings.rs`, which gives windows its name and type.
pub struct Event<T> {
    pub name: &'static str,
    payload: PhantomData<fn(&T)>,
}

impl<T: Serialize> Event<T> {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            payload: PhantomData,
        }
    }

    /// Tells every window that listens.
    pub fn emit(&self, app: &AppHandle, payload: &T) {
        let _ = app.emit(self.name, payload);
    }

    /// Tells `window`, if it's open.
    pub fn emit_to(&self, app: &AppHandle, window: WindowLabel, payload: &T) {
        let target = EventTarget::webview_window(window.to_string());
        let _ = app.emit_to(target, self.name, payload);
    }
}
