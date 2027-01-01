//! A place to open a book at, and how it reaches the window showing that book.
//! It only ever names a spot inside the window's own book: the window gets no
//! new command, file or permission for it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use parallax_library::BookId;
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

use crate::error::CmdResult;

const MAX_HREF: usize = 4_096;
const MAX_CFI: usize = 4_096;
const MAX_QUOTE: usize = 1_000;

/// Where in a book to open it. The reader takes the first that works: the
/// CFI, then the quote within `href`, then the fraction of the whole book,
/// then the start of `href`. In a comic, `href` is a `comic-page/N`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ReaderPlace {
    pub href: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
}

impl ReaderPlace {
    pub fn check(&self) -> CmdResult<()> {
        let href = !self.href.is_empty() && self.href.len() <= MAX_HREF;
        let cfi = self.cfi.as_ref().is_none_or(|cfi| {
            cfi.len() <= MAX_CFI && cfi.starts_with("epubcfi(") && cfi.ends_with(')')
        });
        let quote = self
            .quote
            .as_ref()
            .is_none_or(|quote| quote.chars().count() <= MAX_QUOTE);
        let fraction = self
            .fraction
            .is_none_or(|fraction| (0.0..=1.0).contains(&fraction));
        if href && cfi && quote && fraction {
            Ok(())
        } else {
            Err("that isn't a place in the book".to_owned())
        }
    }
}

#[derive(Default)]
struct Inbox {
    /// The window has asked for its book, so it is listening.
    started: bool,
    waiting: Option<ReaderPlace>,
}

/// The places waiting for reader windows, by book id.
#[derive(Default)]
pub struct Places(Mutex<HashMap<BookId, Inbox>>);

impl Places {
    fn lock(&self) -> MutexGuard<'_, HashMap<BookId, Inbox>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A window for `id` is being made, to open at `place`.
    pub fn opening(&self, id: BookId, place: Option<ReaderPlace>) {
        self.lock().insert(
            id,
            Inbox {
                started: false,
                waiting: place,
            },
        );
    }

    /// Asks the window that has `id` to go to `place`. Returns it if the
    /// window is already running and so must be told now; otherwise it is kept
    /// for when the window asks for its book.
    pub fn deliver(&self, id: BookId, place: ReaderPlace) -> Option<ReaderPlace> {
        let mut inboxes = self.lock();
        let inbox = inboxes.get_mut(&id)?;
        if inbox.started {
            Some(place)
        } else {
            inbox.waiting = Some(place);
            None
        }
    }

    /// The window for `id` is starting: the place it should open at, once.
    pub fn start(&self, id: BookId) -> Option<ReaderPlace> {
        let mut inboxes = self.lock();
        let inbox = inboxes.get_mut(&id)?;
        inbox.started = true;
        inbox.waiting.take()
    }

    pub fn forget(&self, id: BookId) {
        self.lock().remove(&id);
    }
}

/// Tells a running reader to go to `place`. It is serialised from a typed
/// value, so it is data and nothing else.
pub fn push(window: &WebviewWindow, place: &ReaderPlace) {
    if let Ok(json) = serde_json::to_string(place) {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('parallax-place', {{ detail: {json} }}))"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(href: &str) -> ReaderPlace {
        ReaderPlace {
            href: href.to_owned(),
            cfi: None,
            quote: None,
            fraction: None,
        }
    }

    #[test]
    fn places_are_checked() {
        assert!(place("c1.xhtml").check().is_ok());
        assert!(place("").check().is_err());
        assert!(place(&"x".repeat(MAX_HREF + 1)).check().is_err());
        let with = |change: fn(&mut ReaderPlace)| {
            let mut p = place("c1.xhtml");
            change(&mut p);
            p.check()
        };
        assert!(with(|p| p.cfi = Some("epubcfi(/6/2!/4/2)".into())).is_ok());
        assert!(with(|p| p.cfi = Some("javascript:alert(1)".into())).is_err());
        assert!(with(|p| p.quote = Some("é".repeat(MAX_QUOTE))).is_ok());
        assert!(with(|p| p.quote = Some("x".repeat(MAX_QUOTE + 1))).is_err());
        assert!(with(|p| p.fraction = Some(1.0)).is_ok());
        assert!(with(|p| p.fraction = Some(1.5)).is_err());
        assert!(with(|p| p.fraction = Some(-0.1)).is_err());
        assert!(with(|p| p.fraction = Some(f64::NAN)).is_err());
    }

    #[test]
    fn a_place_waits_until_the_window_starts_and_is_used_once() {
        let places = Places::default();
        assert_eq!(
            places.deliver(BookId::new(1), place("a")),
            None,
            "no window"
        );
        places.opening(BookId::new(1), Some(place("a")));
        assert_eq!(
            places.deliver(BookId::new(1), place("b")),
            None,
            "still starting"
        );
        assert_eq!(
            places.start(BookId::new(1)),
            Some(place("b")),
            "the latest wins"
        );
        assert_eq!(
            places.start(BookId::new(1)),
            None,
            "a reload resumes as usual"
        );
        assert_eq!(places.deliver(BookId::new(1), place("c")), Some(place("c")));
        places.forget(BookId::new(1));
        assert_eq!(places.deliver(BookId::new(1), place("d")), None);
        assert_eq!(places.start(BookId::new(1)), None);
    }
}
