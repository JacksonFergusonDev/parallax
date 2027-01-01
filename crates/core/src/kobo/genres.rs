//! "Tidy genres": standard genre names across the library and a Kobo.
//!
//! Finds [tags](crate::genres) and Kobo collections that are a genre written
//! another way and renames them to the standard name, merging into it where it
//! already exists. It works on the library alone when no Kobo is connected.
//! Folders on the Kobo aren't moved; they're read as genres instead.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use parallax_device_kobo::KoboDevice;
use parallax_library::{LibraryHandle, SnapshotOp};
use parallax_metadata::genres;
use parallax_types::ContentId;
use serde::{Deserialize, Serialize};

use crate::genres::{TagChange, plan_tags, rename_tags};
use crate::kobo::Error;
use crate::kobo::collections::{CollectionChange, apply};

/// A Kobo collection to rename, or merge into the standard one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CollectionTidy {
    pub from: String,
    pub to: String,
    pub books: usize,
    /// A collection with the standard name already exists: move the books
    /// into it and delete this one.
    pub merge: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TidyPlan {
    pub tags: Vec<TagChange>,
    pub collections: Vec<CollectionTidy>,
}

/// What would change. Only reads.
pub fn plan(
    library: &mut impl LibraryHandle,
    device: Option<&KoboDevice>,
) -> Result<TidyPlan, Error> {
    let tags = library.with(|library| plan_tags(library))?;
    let mut collections = Vec::new();
    if let Some(device) = device {
        let db = device.open_db()?;
        let existing = db.collections()?;
        let names: HashSet<&str> = existing.iter().map(|c| c.name.as_str()).collect();
        // Two variants of one genre: the first is renamed, the second merges.
        let mut claimed: HashSet<&'static str> = HashSet::new();
        for c in &existing {
            let Some(to) = genres::canonical(&c.name).filter(|to| *to != c.name) else {
                continue;
            };
            let merge = names.contains(to) || !claimed.insert(to);
            collections.push(CollectionTidy {
                from: c.name.clone(),
                to: to.to_owned(),
                books: c.book_count,
                merge,
            });
        }
    }
    Ok(TidyPlan { tags, collections })
}

/// The changes the user chose: (from, to) pairs from a [`TidyPlan`].
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TidyChoice {
    pub tags: Vec<(String, String)>,
    pub collections: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TidyResult {
    /// Library books whose tags changed.
    pub books: usize,
    /// Kobo collections renamed or merged.
    pub collections: usize,
}

/// Applies the chosen renames: library tags, then the Kobo's collections in
/// one backed-up write session. Library books aren't marked as edited (the
/// Kobo doesn't show tags, so their copies there needn't be updated).
pub fn apply_tidy(
    library: &mut impl LibraryHandle,
    device: Option<&KoboDevice>,
    backup_root: &Path,
    choice: &TidyChoice,
) -> Result<TidyResult, Error> {
    let mut result = TidyResult::default();
    let renames: HashMap<&str, &str> = choice
        .tags
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_str()))
        .collect();
    if !renames.is_empty() {
        result.books = library.with(|library| {
            library.snapshot(SnapshotOp::Tidy, None)?;
            rename_tags(library, &renames)
        })?;
    }

    if let Some(device) = device.filter(|_| !choice.collections.is_empty()) {
        let db = device.open_db()?;
        let existing: HashSet<String> = db.collections()?.into_iter().map(|c| c.name).collect();
        let mut members: HashMap<String, Vec<ContentId>> = HashMap::new();
        for (content_id, shelves) in db.memberships()? {
            for shelf in shelves {
                members.entry(shelf).or_default().push(content_id.clone());
            }
        }
        drop(db);
        let mut changes = Vec::new();
        let mut made: HashSet<&str> = HashSet::new();
        for (from, to) in &choice.collections {
            if !existing.contains(from) || from == to {
                continue;
            }
            if existing.contains(to) || made.contains(to.as_str()) {
                changes.push(CollectionChange::Add {
                    name: to.clone(),
                    content_ids: members.get(from).cloned().unwrap_or_default(),
                });
                changes.push(CollectionChange::Delete { name: from.clone() });
            } else {
                changes.push(CollectionChange::Rename {
                    from: from.clone(),
                    to: to.clone(),
                });
                made.insert(to);
            }
            result.collections += 1;
        }
        if !changes.is_empty() {
            apply(device, backup_root, &changes)?;
        }
    }
    Ok(result)
}
