use std::fmt;

use serde::{Deserialize, Serialize};

/// Something read from a file another version of Parallax may have written: a
/// `T`, or the text of one this version doesn't know, which is kept as it is.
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
