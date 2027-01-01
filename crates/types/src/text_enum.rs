/// An enum made with [`text_enum!`], for code that takes any of them.
pub trait TextEnum: Copy + 'static {
    /// The text of each variant, in the order they're listed.
    const TEXTS: &'static [&'static str];

    /// The value stored as `text`, if there is one.
    fn from_text(text: &str) -> Option<Self>;

    /// The text this is stored as.
    fn text(self) -> &'static str;
}

/// Gives an enum the text it's stored as: `ALL`, `as_str`, `parse` and, with
/// the `sqlite` feature, reading and writing it as a column. Implements
/// [`TextEnum`].
///
/// `no_sql` leaves out the column impls, for an enum whose database spells it
/// differently, so it can't be bound there by mistake.
#[macro_export]
macro_rules! text_enum {
    (no_sql $ty:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        impl $ty {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }

            /// The value stored as `text`, if there is one.
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl ::std::fmt::Display for $ty {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.pad(self.as_str())
            }
        }

        impl $crate::TextEnum for $ty {
            const TEXTS: &'static [&'static str] = &[$($text),+];

            fn from_text(text: &str) -> Option<Self> {
                Self::parse(text)
            }

            fn text(self) -> &'static str {
                self.as_str()
            }
        }

    };
    ($ty:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $crate::text_enum!(no_sql $ty { $($variant = $text),+ });
        $crate::text_enum_sql!($ty);
    };
}

#[doc(hidden)]
#[macro_export]
#[cfg(feature = "sqlite")]
macro_rules! text_enum_sql {
    ($ty:ident) => {
        impl $crate::rusqlite::types::ToSql for $ty {
            fn to_sql(&self) -> $crate::rusqlite::Result<$crate::rusqlite::types::ToSqlOutput<'_>> {
                Ok($crate::rusqlite::types::ToSqlOutput::from(self.as_str()))
            }
        }

        impl $crate::rusqlite::types::FromSql for $ty {
            fn column_result(
                value: $crate::rusqlite::types::ValueRef<'_>,
            ) -> $crate::rusqlite::types::FromSqlResult<Self> {
                let text = value.as_str()?;
                Self::parse(text).ok_or_else(|| {
                    $crate::rusqlite::types::FromSqlError::Other(
                        format!("unknown value {text:?}").into(),
                    )
                })
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
#[cfg(not(feature = "sqlite"))]
macro_rules! text_enum_sql {
    ($ty:ident) => {};
}
