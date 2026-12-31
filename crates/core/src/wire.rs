//! How results reach the desktop app and `--json` output.

use std::fmt::Display;

use serde::{Serialize, Serializer};

/// Writes what came of one book as `{"Ok": …}` or `{"Err": "message"}`. This is
/// the only place a typed error becomes text on its way out of the core.
pub(crate) fn result<T, E, S>(result: &Result<T, E>, serializer: S) -> Result<S::Ok, S::Error>
where
    T: Serialize,
    E: Display,
    S: Serializer,
{
    result
        .as_ref()
        .map_err(ToString::to_string)
        .serialize(serializer)
}
