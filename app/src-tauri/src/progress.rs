//! Progress that commands report while they work.

use serde::Serialize;
use tauri::ipc::{Channel, IpcResponse};

#[derive(Clone, Serialize)]
pub struct ImportProgress {
    pub index: usize,
    pub total: usize,
    pub title: String,
}

#[derive(Serialize)]
pub struct BookProgress {
    pub completed: usize,
    pub total: usize,
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_fraction: Option<f64>,
}

/// Sends `event` if the caller asked for progress.
pub fn send<T: IpcResponse>(channel: Option<&Channel<T>>, event: T) {
    if let Some(channel) = channel {
        let _ = channel.send(event);
    }
}

pub fn report_books(
    channel: Option<&Channel<BookProgress>>,
    completed: usize,
    total: usize,
    title: Option<&str>,
) {
    send(
        channel,
        BookProgress {
            completed,
            total,
            title: title.map(str::to_owned),
            file_fraction: None,
        },
    );
}
