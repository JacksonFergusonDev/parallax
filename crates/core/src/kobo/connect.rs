//! What happens when a Kobo connects, the same in the app and the CLI.

use std::path::Path;

use parallax_device_kobo::KoboDevice;
use parallax_library::LibraryHandle;
use serde::Serialize;

use crate::kobo::annotations::sync_annotations;
use crate::kobo::collections::reconcile_series;
use crate::kobo::layout;
use crate::kobo::reading::{PlacesSynced, restore_positions, sync_reader_places, sync_reading};
use crate::kobo::rules::{self, Trigger};
use crate::settings::{
    KOBO_LAYOUT, KOBO_POSITIONS, KOBO_READER_SYNC, KOBO_RULES, KOBO_SERIES, is_on,
};

/// What [`reconcile`] did. A step turned off in Settings counts nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Reconciled {
    /// Books whose series was applied.
    pub series: usize,
    /// Books added to collections by grouping rules.
    pub grouped: usize,
    /// Books sent again whose place was put back.
    pub positions: usize,
    /// Books given the reading layout from Settings.
    pub layout: usize,
    /// Books whose place moved between the Kobo and the desktop reader.
    pub places: PlacesSynced,
    /// Library books whose reading progress changed.
    pub reading: usize,
    /// Highlights, notes and bookmarks new, changed or removed on the device.
    pub annotations: usize,
}

/// One step of [`reconcile`] that has finished, with what it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Series(usize),
    Grouped(usize),
    Positions(usize),
    Layout(usize),
    Reading(usize),
    Places(PlacesSynced),
    Annotations(usize),
}

/// On connect: applies series to books Nickel has imported since they were
/// sent, runs enabled grouping rules, puts back places in books sent again and
/// gives new books the reading layout, each as Settings say, then copies
/// reading progress and annotations into the library and keeps places the same
/// in the desktop reader. Opens no write session when there's nothing to do.
///
/// The first step to fail ends it. `on_step` hears about each step as it
/// finishes, including ones turned off, so work done before a failure can be
/// reported.
pub fn reconcile(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
    mut on_step: impl FnMut(Done),
) -> parallax_device_kobo::Result<Reconciled> {
    let mut done = Reconciled::default();
    let settings = library.with(|library| {
        [
            KOBO_SERIES,
            KOBO_RULES,
            KOBO_POSITIONS,
            KOBO_LAYOUT,
            KOBO_READER_SYNC,
        ]
        .map(|key| is_on(library, key))
    });
    let [series, rules, positions, layout, places] = settings;
    if series {
        done.series = reconcile_series(library, device, backup_root)?;
    }
    on_step(Done::Series(done.series));
    if rules {
        done.grouped = rules::run(library, device, backup_root, Trigger::Automatic)?;
    }
    on_step(Done::Grouped(done.grouped));
    // Before reading progress is synced, which would record a book
    // sent again as unread.
    if positions {
        done.positions = restore_positions(library, device, backup_root)?;
    }
    on_step(Done::Positions(done.positions));
    if layout {
        done.layout = layout::apply_to_new(library, device, backup_root)?;
    }
    on_step(Done::Layout(done.layout));
    done.reading = sync_reading(library, device)?;
    on_step(Done::Reading(done.reading));
    // After reading progress, so the place the Kobo reports is current.
    if places {
        done.places = sync_reader_places(library, device, backup_root)?;
    }
    on_step(Done::Places(done.places));
    done.annotations = sync_annotations(library, device)?;
    on_step(Done::Annotations(done.annotations));
    Ok(done)
}
