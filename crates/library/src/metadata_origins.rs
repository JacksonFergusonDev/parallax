use std::collections::BTreeMap;

use parallax_types::{MetadataSource, Recorded};
use serde::{Deserialize, Serialize};

use crate::Book;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MetadataField {
    Authors,
    Contributors,
    Series,
    SeriesIndex,
    Tags,
    Publisher,
    Description,
}

impl MetadataField {
    pub(crate) const ALL: [Self; 7] = [
        Self::Authors,
        Self::Contributors,
        Self::Series,
        Self::SeriesIndex,
        Self::Tags,
        Self::Publisher,
        Self::Description,
    ];

    pub(crate) fn changed(self, before: &Book, after: &Book) -> bool {
        match self {
            Self::Authors => before.authors != after.authors,
            Self::Contributors => before.contributors != after.contributors,
            Self::Series => before.series != after.series,
            Self::SeriesIndex => before.series_index != after.series_index,
            Self::Tags => before.tags != after.tags,
            Self::Publisher => before.publisher != after.publisher,
            Self::Description => before.description != after.description,
        }
    }

    /// Whether a manual edit should lock this field against later lookups.
    /// Adding personal tags (such as `to-read`) leaves genre lookup enabled;
    /// removing or clearing tags locks them.
    pub(crate) fn locked_by_manual_edit(self, before: &Book, after: &Book) -> bool {
        match self {
            Self::Tags => before
                .tags
                .iter()
                .any(|old| !after.tags.iter().any(|new| new.eq_ignore_ascii_case(old))),
            _ => self.changed(before, after),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", content = "sources", rename_all = "snake_case")]
pub enum MetadataOrigin {
    Manual,
    Lookup(Vec<Recorded<MetadataSource>>),
}

pub type MetadataOrigins = BTreeMap<MetadataField, MetadataOrigin>;
pub type MetadataSources = BTreeMap<MetadataField, Vec<Recorded<MetadataSource>>>;
