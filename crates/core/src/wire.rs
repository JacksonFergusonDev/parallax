//! How results reach the desktop app and `--json` output.

use std::fmt::Display;

use serde::{Serialize, Serializer};

/// Writes what came of one book as `{"Ok": …}` or `{"Err": "message"}`. This is
/// the only place a typed error becomes text on its way out of the core.
///
/// The bindings can't see through this, so a field written with it gives them its
/// type with `String` for the error. Name that type once, generic in the error,
/// for the field and the bindings, and follow the struct with a `const _` that
/// only compiles while the field has it.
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
