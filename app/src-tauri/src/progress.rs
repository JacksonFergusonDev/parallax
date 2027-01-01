//! Progress that commands report while they work.

use std::marker::PhantomData;

use serde::{Deserialize, Serialize};
use tauri::Webview;
use tauri::ipc::{Channel, IpcResponse, JavaScriptChannelId};

#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ImportProgress {
    pub index: usize,
    pub total: usize,
    pub title: String,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct BookProgress {
    pub completed: usize,
    pub total: usize,
    pub title: Option<String>,
    /// How much of the book being removed has been saved for undo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_fraction: Option<f64>,
}

/// A command's `progress` argument: the window's channel for `T`, if it asked
/// for progress.
#[derive(Deserialize)]
#[serde(transparent, bound = "")]
pub struct ReportTo<T> {
    channel: Option<JavaScriptChannelId>,
    #[serde(skip)]
    event: PhantomData<fn(T)>,
}

impl<T> ReportTo<T> {
    pub fn open(self, webview: Webview) -> Option<Channel<T>> {
        self.channel.map(|id| id.channel_on(webview))
    }
}

/// The window passes the channel itself, which Tauri sends as its id.
#[cfg(test)]
impl<T: specta::Type> specta::Type for ReportTo<T> {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        Option::<Channel<T>>::definition(types)
    }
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
