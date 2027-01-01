//! The times the library writes down.

use chrono::{DateTime, SecondsFormat, Utc};

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// When a book was changed or sent. To the millisecond, as the two are compared
/// and an edit can come moments after a book was read for sending.
pub(crate) fn now_millis() -> String {
    stamp(Utc::now())
}

pub(crate) fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}
