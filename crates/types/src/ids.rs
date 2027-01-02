//! Names for things: those devices give, which are text, and the numbers
//! databases give their rows. Several often go to one function, so each has
//! its own type to keep them from being swapped. None turns into plain text or
//! a number by itself, as that would let one pass for another again.

use std::borrow::Borrow;
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

macro_rules! text_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[cfg_attr(feature = "bindings", derive(specta::Type))]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(text: impl Into<String>) -> Self {
                Self(text.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        // `str` hashes and compares as the id does, so maps can be asked with either.
        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.pad(&self.0)
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl PartialEq<String> for $name {
            fn eq(&self, other: &String) -> bool {
                self.0 == *other
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::types::ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
                self.0.to_sql()
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::types::FromSql for $name {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                String::column_result(value).map(Self)
            }
        }
    };
}

pub(crate) use text_id;

text_id! {
    /// An e-reader's serial number, or what stands in for one on a Kindle
    /// drive that doesn't say.
    DeviceSerial
}

text_id! {
    /// A file on a device, relative to its storage and with `/` between folders.
    DevicePath
}

text_id! {
    /// What a device calls a book: a Kobo's `ContentID`, or a Kindle file's path.
    ContentId
}

text_id! {
    /// What a Kobo calls a book's cover, and names its cached copies after: the
    /// database's `ImageId`.
    ImageId
}

text_id! {
    /// The SHA-256 of a whole book file, in lowercase hex.
    FileHash
}

impl AsRef<Path> for DevicePath {
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl FileHash {
    /// Hashes the file at `path`, and says how many bytes it has.
    pub fn of_file(path: &Path) -> io::Result<(Self, u64)> {
        let mut file = File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1 << 16];
        let mut size = 0u64;
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            size += n as u64;
        }
        let hex = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok((Self(hex), size))
    }
}

/// Defines the id of a database's rows: a number that isn't any other id, nor
/// any other number.
///
/// ```
/// parallax_types::int_id!(ShelfId);
/// parallax_types::int_id!(LoanId);
/// fn open(_: ShelfId) {}
/// open(ShelfId::new(1));
/// ```
///
/// Another id doesn't compile in its place:
///
/// ```compile_fail,E0308
/// parallax_types::int_id!(ShelfId);
/// parallax_types::int_id!(LoanId);
/// fn open(_: ShelfId) {}
/// open(LoanId::new(1));
/// ```
///
/// nor does a plain number:
///
/// ```compile_fail,E0308
/// parallax_types::int_id!(ShelfId);
/// parallax_types::int_id!(LoanId);
/// fn open(_: ShelfId) {}
/// open(1);
/// ```
///
/// nor does an id pass for a number:
///
/// ```compile_fail,E0308
/// parallax_types::int_id!(ShelfId);
/// let row: i64 = ShelfId::new(1);
/// ```
///
/// The crate calling this needs `serde`, and `specta` for its own `bindings`
/// feature.
#[macro_export]
macro_rules! int_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            Hash,
            PartialOrd,
            Ord,
            ::serde::Serialize,
            ::serde::Deserialize,
        )]
        #[cfg_attr(feature = "bindings", derive(::specta::Type))]
        #[serde(transparent)]
        pub struct $name(i64);

        impl $name {
            pub const fn new(id: i64) -> Self {
                Self(id)
            }

            pub const fn get(self) -> i64 {
                self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&self.0, f)
            }
        }

        /// Reads an id someone typed, or one in a name Parallax made from it.
        impl ::std::str::FromStr for $name {
            type Err = ::std::num::ParseIntError;

            fn from_str(text: &str) -> ::std::result::Result<Self, Self::Err> {
                text.parse().map(Self)
            }
        }

        $crate::int_id_sql!($name);
    };
}

#[doc(hidden)]
#[macro_export]
#[cfg(feature = "sqlite")]
macro_rules! int_id_sql {
    ($name:ident) => {
        impl $crate::rusqlite::types::ToSql for $name {
            fn to_sql(&self) -> $crate::rusqlite::Result<$crate::rusqlite::types::ToSqlOutput<'_>> {
                Ok($crate::rusqlite::types::ToSqlOutput::from(self.0))
            }
        }

        impl $crate::rusqlite::types::FromSql for $name {
            fn column_result(
                value: $crate::rusqlite::types::ValueRef<'_>,
            ) -> $crate::rusqlite::types::FromSqlResult<Self> {
                <i64 as $crate::rusqlite::types::FromSql>::column_result(value).map(Self)
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
#[cfg(not(feature = "sqlite"))]
macro_rules! int_id_sql {
    ($name:ident) => {};
}

int_id! {
    /// A book in the library.
    BookId
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_plain_numbers_and_text_in_json() {
        let id = BookId::new(42);
        assert_eq!(serde_json::to_string(&id).unwrap(), "42");
        assert_eq!(serde_json::from_str::<BookId>("42").unwrap(), id);
        assert_eq!(format!("{id:>4}"), "  42");
        assert_eq!("42".parse(), Ok(id));
        assert!("4x".parse::<BookId>().is_err());
        // As a key, such as in the matches a window gets for its books.
        let map = std::collections::BTreeMap::from([(id, DevicePath::from("a/b.epub"))]);
        let json = serde_json::to_string(&map).unwrap();
        assert_eq!(json, r#"{"42":"a/b.epub"}"#);
        assert_eq!(
            serde_json::from_str::<std::collections::BTreeMap<BookId, DevicePath>>(&json).unwrap(),
            map
        );
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn ids_are_plain_integers_and_text_in_the_database() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let (id, hash) = (BookId::new(42), FileHash::from("ab12"));
        let row = conn
            .query_row(
                "SELECT ?1, typeof(?1), ?2, typeof(?2)",
                rusqlite::params![id, hash],
                |r| {
                    Ok((
                        r.get::<_, BookId>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, FileHash>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row, (id, "integer".into(), hash, "text".into()));
    }

    #[test]
    fn a_file_hash_is_lowercase_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, "abc").unwrap();
        let (hash, size) = FileHash::of_file(&path).unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(size, 3);
        assert!(FileHash::of_file(&dir.path().join("missing")).is_err());
    }
}
