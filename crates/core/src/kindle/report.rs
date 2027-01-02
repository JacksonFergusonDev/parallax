//! A Kindle device report, to share when a Kindle isn't supported well.

use std::collections::BTreeMap;

use parallax_device::Transport;
use parallax_device_kindle::books::KindleBook;
use parallax_device_kindle::{KindleDevice, collections, krds, thumbnails};
use serde::Serialize;

/// What a Kindle report holds: no titles, serial or reading data.
#[derive(Debug, Serialize)]
pub struct KindleReport {
    format: u32,
    model: String,
    firmware: String,
    transport: Transport,
    books: usize,
    extensions: BTreeMap<String, usize>,
    sidecar_folders: usize,
    has_clippings: bool,
    has_thumbnails_folder: bool,
    has_collections_json: bool,
}

/// Describes `device`, holding `books`. Only reads it.
pub fn report(device: &KindleDevice, books: &[KindleBook]) -> KindleReport {
    let storage = device.storage();
    let mut extensions = BTreeMap::new();
    for b in books {
        *extensions.entry(b.extension()).or_insert(0) += 1;
    }
    KindleReport {
        format: 1,
        model: device.model_name().to_owned(),
        firmware: device.info().firmware,
        transport: device.transport(),
        books: books.len(),
        extensions,
        sidecar_folders: books
            .iter()
            .filter(|b| b.reading != krds::ReadingData::default())
            .count(),
        has_clippings: storage
            .exists(&parallax_device_kindle::CLIPPINGS_FILE.into())
            .unwrap_or(false),
        has_thumbnails_folder: storage
            .is_dir(&thumbnails::THUMBNAILS_DIR.into())
            .unwrap_or(false),
        has_collections_json: storage
            .exists(&collections::COLLECTIONS_FILE.into())
            .unwrap_or(false),
    }
}
