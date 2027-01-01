//! `PARALLAX_E2E_LOOSE` (see `e2e.rs`): a reader page without its CSP.
//! Compiled only with the `e2e` feature.

use std::borrow::Cow;

use tauri::{Manager, Runtime, WebviewWindowBuilder};

const LOOSE_CSP: &str = "default-src * 'unsafe-inline' 'unsafe-eval' data: blob: ipc:; \
    script-src * 'unsafe-inline' 'unsafe-eval' data: blob:; \
    connect-src * ipc: http://ipc.localhost";

pub fn reader_window<R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'_, R, M>,
) -> WebviewWindowBuilder<'_, R, M> {
    if std::env::var_os("PARALLAX_E2E_LOOSE").is_none() {
        return builder;
    }
    builder.on_web_resource_request(|request, response| {
        if !request.uri().path().ends_with("reader.html") {
            return;
        }
        let page = String::from_utf8_lossy(response.body()).into_owned();
        let page = page.replacen(
            "http-equiv=\"Content-Security-Policy\"",
            "name=\"removed-csp\"",
            1,
        );
        *response.body_mut() = Cow::Owned(page.into_bytes());
        response
            .headers_mut()
            .insert("content-security-policy", LOOSE_CSP.parse().unwrap());
    })
}
