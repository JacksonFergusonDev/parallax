use std::fmt;

use serde::{Deserialize, Serialize};

use crate::TextEnum;

/// Something read from a file that another version of Parallax, or something
/// else, may have written: a `T`, or the text of one this version doesn't
/// know, which is kept as it is.
///
/// Reading it also takes serde's map form of a known unit variant, such as
/// `{"trl": null}`, which Parallax never writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(untagged)]
pub enum Recorded<T> {
    Known(T),
    Other(String),
}

impl<T> From<T> for Recorded<T> {
    fn from(value: T) -> Self {
        Self::Known(value)
    }
}

impl<T: TextEnum> Recorded<T> {
    /// The text it's saved as.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(value) => value.text(),
            Self::Other(text) => text,
        }
    }
}

impl<T: TextEnum> From<String> for Recorded<T> {
    fn from(text: String) -> Self {
        T::from_text(&text).map_or(Self::Other(text), Self::Known)
    }
}

impl<T: TextEnum> From<&str> for Recorded<T> {
    fn from(text: &str) -> Self {
        T::from_text(text).map_or_else(|| Self::Other(text.to_owned()), Self::Known)
    }
}

impl<T: PartialEq> PartialEq<T> for Recorded<T> {
    fn eq(&self, other: &T) -> bool {
        matches!(self, Self::Known(value) if value == other)
    }
}

impl<T: fmt::Display> fmt::Display for Recorded<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known(value) => value.fmt(f),
            Self::Other(text) => f.pad(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Recorded;
    use crate::ReadStatus;

    #[test]
    fn an_unknown_value_is_written_back_as_it_was() {
        let read = |json| serde_json::from_str::<Recorded<ReadStatus>>(json).unwrap();
        assert_eq!(read(r#""finished""#), ReadStatus::Finished);
        let other = read(r#""abandoned""#);
        assert_eq!(other, Recorded::Other("abandoned".into()));
        assert_eq!(serde_json::to_string(&other).unwrap(), r#""abandoned""#);
        assert_eq!(other.to_string(), "abandoned");
    }
}
