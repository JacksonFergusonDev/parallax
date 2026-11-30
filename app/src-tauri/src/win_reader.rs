//! Subframe navigation guard for Windows WebView2.
//!
//! `wry` hooks `on_navigation` to `NavigationStarting` (top-level only) on
//! WebView2, whereas WKWebView and WebKitGTK run it for iframes too. Without
//! `FrameNavigationStarting`, a hostile EPUB chapter with
//! `<meta http-equiv="refresh">` can navigate its own iframe to an error page
//! before CSP finishes blocking it, breaking the reader's view cache.

#![allow(unsafe_code)]

use tauri::{Url, WebviewWindow};
use webview2_com::{NavigationStartingEventHandler, take_pwstr};
use windows_core::PWSTR;

/// Enforces `allow` on subframe navigations inside `window`.
pub(crate) fn guard_subframes(window: &WebviewWindow, allow: fn(&Url) -> bool) {
    let _ = window.with_webview(move |platform| {
        // SAFETY: `platform.controller()` is a live WebView2 controller on the UI thread.
        let Ok(webview) = (unsafe { platform.controller().CoreWebView2() }) else {
            return;
        };
        let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut uri = PWSTR::null();
            // SAFETY: `uri` is a valid out-pointer freed by `take_pwstr`.
            unsafe { args.Uri(&raw mut uri)? };
            let uri = take_pwstr(uri);
            let ok = Url::parse(&uri).is_ok_and(|url| allow(&url));
            // SAFETY: `args` is a valid COM interface pointer for this callback.
            unsafe { args.SetCancel(!ok)? };
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: `handler` is a valid COM callback and `token` is a valid out-pointer.
        let _ = unsafe { webview.add_FrameNavigationStarting(&handler, &raw mut token) };
    });
}
