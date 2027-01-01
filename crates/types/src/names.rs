//! Names that are saved in files and sent to windows: where metadata came
//! from, what a contributor did, and the catalogues comics are matched in.

use serde::{Deserialize, Serialize};

use crate::text_enum;

/// A [`text_enum!`] that JSON writes as its text too, from the one list.
macro_rules! named_enum {
    ($(#[$meta:meta])* $name:ident {
        $($(#[$doc:meta])* $variant:ident = $text:tt),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[cfg_attr(feature = "bindings", derive(specta::Type))]
        pub enum $name {
            $($(#[$doc])* #[serde(rename = $text)] $variant),+
        }

        text_enum!($name { $($variant = $text),+ });
    };
}

named_enum! {
    /// Where something known about a book came from. The text is what's
    /// shown, and what's saved in the library, so it never changes.
    MetadataSource {
        Wikidata = "Wikidata",
        OpenLibrary = "Open Library",
        GoogleBooks = "Google Books",
        AppleBooks = "Apple Books",
        Mangainfo = "Mangainfo",
        Metron = "Metron",
        /// The series a connected Kobo shows.
        Kobo = "Kobo",
        /// The folder a book sits in on a Kobo.
        KoboFolder = "Kobo folder",
        FileName = "File name",
        SameSeries = "Same series in your library",
    }
}

named_enum! {
    /// The MARC relator codes Parallax names, for what a contributor did.
    /// Books carry others, which are kept as they are.
    MarcRole {
        Translator = "trl",
        Illustrator = "ill",
        Editor = "edt",
        Artist = "art",
        Colourist = "clr",
        Narrator = "nrt",
        Introduction = "aui",
        Afterword = "aft",
        CoverDesigner = "cov",
        Photographer = "pht",
        Annotator = "ann",
        Contributor = "ctb",
    }
}

/// An online catalogue of comics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Catalog {
    Mangainfo,
    Metron,
}

impl Catalog {
    pub const ALL: &'static [Self] = &[Self::Mangainfo, Self::Metron];

    pub const fn source(self) -> MetadataSource {
        match self {
            Self::Mangainfo => MetadataSource::Mangainfo,
            Self::Metron => MetadataSource::Metron,
        }
    }

    pub const fn label(self) -> &'static str {
        self.source().as_str()
    }

    /// The scheme of a book's identifier that links to its record here.
    pub const fn scheme(self) -> &'static str {
        match self {
            Self::Mangainfo => "mangainfo-url",
            Self::Metron => "metron-url",
        }
    }

    /// The catalogue an identifier of this scheme links to, if it's one of them.
    pub fn from_scheme(scheme: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.scheme() == scheme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Recorded;

    #[test]
    fn names_are_the_same_in_json() {
        for source in MetadataSource::ALL {
            assert_eq!(serde_json::to_value(source).unwrap(), source.as_str());
        }
        for role in MarcRole::ALL {
            assert_eq!(serde_json::to_value(role).unwrap(), role.as_str());
        }
    }

    #[test]
    fn text_is_known_only_when_spelled_exactly() {
        assert_eq!(Recorded::<MarcRole>::from("trl"), MarcRole::Translator);
        for other in ["TRL", " trl", "aut", "", "free text"] {
            let role = Recorded::<MarcRole>::from(other);
            assert_eq!(role, Recorded::Other(other.to_owned()));
            assert_eq!(role.as_str(), other);
            let json = serde_json::to_string(&role).unwrap();
            assert_eq!(
                serde_json::from_str::<Recorded<MarcRole>>(&json).unwrap(),
                role
            );
        }
    }

    #[test]
    fn schemes_find_their_catalogue() {
        for catalog in Catalog::ALL {
            assert_eq!(Catalog::from_scheme(catalog.scheme()), Some(*catalog));
        }
        for scheme in ["metron", "Metron-URL", "isbn", ""] {
            assert_eq!(Catalog::from_scheme(scheme), None);
        }
    }
}
