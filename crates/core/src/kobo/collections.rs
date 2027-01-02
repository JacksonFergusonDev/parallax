//! Collection management and the follow-ups to sending: writing collection
//! memberships for just-sent books, applying series once Nickel has imported
//! them, and turning device folders into collections.

use std::collections::BTreeMap;
use std::path::Path;

use parallax_device::DeviceBook;
use parallax_device_kobo::{
    BOOKS_DIR, DeviceOp, KoboDevice, LogEntry, add_to_collection, create_collection,
    delete_collection, remove_from_collection, rename_collection, set_series,
};
use parallax_library::LibraryHandle;
use parallax_types::ContentId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollectionChange {
    Create {
        name: String,
    },
    Rename {
        from: String,
        to: String,
    },
    Delete {
        name: String,
    },
    Add {
        name: String,
        content_ids: Vec<ContentId>,
    },
    Remove {
        name: String,
        content_ids: Vec<ContentId>,
    },
}

/// Applies changes in order, in one backed-up write session and one
/// transaction: either all of them land or none do.
pub fn apply(
    device: &KoboDevice,
    backup_root: &Path,
    changes: &[CollectionChange],
) -> parallax_device_kobo::Result<()> {
    let mut writer = device.open_writer(backup_root)?;
    let result = writer.transaction(|tx| {
        for change in changes {
            match change {
                CollectionChange::Create { name } => create_collection(tx, name)?,
                CollectionChange::Rename { from, to } => rename_collection(tx, from, to)?,
                CollectionChange::Delete { name } => delete_collection(tx, name)?,
                CollectionChange::Add { name, content_ids } => {
                    add_to_collection(tx, name, content_ids)?;
                }
                CollectionChange::Remove { name, content_ids } => {
                    remove_from_collection(tx, name, content_ids)?;
                }
            }
        }
        Ok(())
    });
    if result.is_ok() {
        for change in changes {
            writer.log(change.log_entry());
        }
    }
    writer.close()?;
    result
}

impl CollectionChange {
    fn log_entry(&self) -> LogEntry {
        let entry = LogEntry::new(DeviceOp::Collection);
        match self {
            Self::Create { name } => entry.detail(format!("create “{name}”")),
            Self::Rename { from, to } => entry.detail(format!("rename “{from}” to “{to}”")),
            Self::Delete { name } => entry.detail(format!("delete “{name}”")),
            Self::Add { name, content_ids } => entry
                .ids(content_ids.clone())
                .detail(format!("add to “{name}”")),
            Self::Remove { name, content_ids } => entry
                .ids(content_ids.clone())
                .detail(format!("remove from “{name}”")),
        }
    }
}

/// Books grouped by the folder they sit in on the device
/// (`KEpub/<Folder>/…`, or `<Folder>/…` outside `KEpub`). A folder that is a
/// genre is named by the genre's standard name ("Sci-Fi" → "Science
/// Fiction"), so variant folders share one collection.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FolderGroup {
    pub folder: String,
    pub content_ids: Vec<ContentId>,
}

pub fn folder_groups(books: &[DeviceBook]) -> Vec<FolderGroup> {
    let mut groups: BTreeMap<String, Vec<ContentId>> = BTreeMap::new();
    for book in books {
        let Some(path) = &book.path else { continue };
        let mut parts: Vec<&str> = path.as_str().split('/').collect();
        parts.pop(); // file name
        if parts.first() == Some(&BOOKS_DIR) {
            parts.remove(0);
        }
        if let Some(folder) = parts.first().filter(|f| !f.is_empty()) {
            let name = parallax_metadata::genres::canonical(folder).unwrap_or(folder);
            groups
                .entry(name.to_owned())
                .or_default()
                .push(book.id.clone());
        }
    }
    groups
        .into_iter()
        .map(|(folder, content_ids)| FolderGroup {
            folder,
            content_ids,
        })
        .collect()
}

/// Library books on this device whose series Nickel doesn't show yet
/// (Nickel ignores series in sideloaded EPUBs, and the database row only
/// exists after import, so series are applied on the next connection).
#[derive(Debug, Clone, Serialize)]
pub struct PendingSeries {
    pub content_id: ContentId,
    pub series: String,
    pub series_index: Option<String>,
}

pub fn pending_series(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_device_kobo::Result<Vec<PendingSeries>> {
    let serial = &device.version().serial;
    let no_copies = library
        .with(|library| library.device_copies(serial))
        .is_ok_and(|copies| copies.is_empty());
    if no_copies {
        return Ok(Vec::new());
    }
    let shown: BTreeMap<ContentId, (Option<String>, Option<String>)> = device
        .open_db()?
        .books()?
        .into_iter()
        .map(|b| (b.id, (b.series, b.series_number)))
        .collect();
    Ok(library.with(|library| {
        let copies = library.device_copies(serial).unwrap_or_default();
        copies
            .into_iter()
            .filter_map(|copy| {
                let book = library.book(copy.book_id).ok()?;
                let series = book.series?;
                let (on_device, number) = shown.get(&copy.content_id)?; // not imported yet
                let index = book.series_index;
                let same = on_device.as_deref() == Some(series.as_str())
                    && number.as_deref().map(normalise_index)
                        == index.as_deref().map(normalise_index);
                (!same).then_some(PendingSeries {
                    content_id: copy.content_id,
                    series,
                    series_index: index,
                })
            })
            .collect()
    }))
}

/// "1.0" and "1" are the same position.
fn normalise_index(s: &str) -> String {
    s.parse::<f64>()
        .map_or_else(|_| s.trim().to_owned(), |n| n.to_string())
}

/// Writes pending series to the device. No write session is opened when
/// nothing is pending. Returns how many books were updated.
pub fn reconcile_series(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
) -> parallax_device_kobo::Result<usize> {
    let pending = pending_series(library, device)?;
    if pending.is_empty() {
        return Ok(0);
    }
    let mut writer = device.open_writer(backup_root)?;
    let updated = writer.transaction(|tx| {
        let mut n = 0;
        for p in &pending {
            if set_series(
                tx,
                &p.content_id,
                Some(&p.series),
                p.series_index.as_deref(),
            )? {
                n += 1;
            }
        }
        Ok(n)
    });
    if updated.is_ok() {
        writer.log(
            LogEntry::new(DeviceOp::Series)
                .ids(pending.iter().map(|p| p.content_id.clone()))
                .detail("applied series to imported books"),
        );
    }
    writer.close()?;
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(path: &str) -> DeviceBook {
        DeviceBook {
            id: format!("file:///mnt/onboard/{path}").into(),
            title: path.into(),
            author: None,
            path: Some(path.into()),
            sideloaded: true,
            series: None,
            series_number: None,
            read_status: parallax_device::ReadStatus::Unread,
            percent_read: 0,
            last_read: None,
            reading_time_secs: None,
            added: None,
            file_size: None,
            collections: vec![],
        }
    }

    #[test]
    fn groups_by_folder() {
        let books = [
            book("KEpub/Fantasy/a.kepub.epub"),
            book("KEpub/Fantasy/Sub/b.kepub.epub"),
            book("KEpub/Horror/c.kepub.epub"),
            book("KEpub/loose.kepub.epub"),
            book("Comics/d.epub"),
            book("root.epub"),
            book("KEpub/Sci-Fi/e.kepub.epub"),
            book("SciFi/f.epub"),
        ];
        let groups = folder_groups(&books);
        let summary: Vec<(&str, usize)> = groups
            .iter()
            .map(|g| (g.folder.as_str(), g.content_ids.len()))
            .collect();
        assert_eq!(
            summary,
            [
                ("Comics", 1),
                ("Fantasy", 2),
                ("Horror", 1),
                ("Science Fiction", 2)
            ]
        );
    }

    #[test]
    fn index_normalisation() {
        assert_eq!(normalise_index("1.0"), normalise_index("1"));
        assert_ne!(normalise_index("1.5"), normalise_index("1"));
    }
}
