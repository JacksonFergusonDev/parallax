//! A reading layout (font, size, spacing, margins, alignment) kept in the
//! library's settings and set on books on a Kobo, as Kobo Utilities' "Set
//! reader font settings" does.

use std::path::Path;

use parallax_device_kobo::{KoboDevice, Layout, apply_layout};
use parallax_library::{Library, LibraryHandle};
use parallax_types::ContentId;

use crate::settings::{
    KOBO_LAYOUT_ALIGNMENT, KOBO_LAYOUT_FONT, KOBO_LAYOUT_LINE_HEIGHT, KOBO_LAYOUT_MARGINS,
    KOBO_LAYOUT_SIZE,
};

/// The layout the settings describe. Unreadable or unset parts are left to
/// Nickel.
pub fn saved_layout(library: &Library) -> Layout {
    Layout {
        font_family: KOBO_LAYOUT_FONT.get(library),
        font_size: KOBO_LAYOUT_SIZE.get(library),
        line_height: KOBO_LAYOUT_LINE_HEIGHT.get(library),
        margins: KOBO_LAYOUT_MARGINS.get(library),
        alignment: KOBO_LAYOUT_ALIGNMENT.get(library),
    }
}

/// Sets `layout` on these books. Returns how many changed.
pub fn apply(
    device: &KoboDevice,
    backup_root: &Path,
    content_ids: &[ContentId],
    layout: &Layout,
) -> parallax_device_kobo::Result<usize> {
    if content_ids.is_empty() || layout.is_empty() {
        return Ok(0);
    }
    let mut writer = device.open_writer(backup_root)?;
    let changed = apply_layout(&mut writer, content_ids, layout);
    writer.close()?;
    changed
}

/// Library books on `device` that Nickel has imported and that have no
/// reading settings of their own.
pub fn pending(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_device_kobo::Result<Vec<ContentId>> {
    let serial = device.version().serial.clone();
    let copies = library
        .with(|library| library.device_copies(&serial))
        .unwrap_or_default();
    if copies.is_empty() {
        return Ok(Vec::new());
    }
    let db = device.open_db()?;
    let set = db.books_with_layout()?;
    let imported: Vec<ContentId> = db.books()?.into_iter().map(|b| b.id).collect();
    Ok(copies
        .into_iter()
        .map(|c| c.content_id)
        .filter(|id| imported.contains(id) && !set.contains(id))
        .collect())
}

/// Gives library books without their own settings the saved layout.
pub fn apply_to_new(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    backup_root: &Path,
) -> parallax_device_kobo::Result<usize> {
    let layout = library.with(|library| saved_layout(library));
    if layout.is_empty() {
        return Ok(0);
    }
    apply(device, backup_root, &pending(library, device)?, &layout)
}

#[cfg(test)]
mod tests {
    use parallax_device_kobo::Alignment;

    use super::*;

    #[test]
    fn reads_the_layout_from_settings() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        assert!(saved_layout(&library).is_empty());
        for (key, value) in [
            (KOBO_LAYOUT_FONT.key, "Georgia"),
            (KOBO_LAYOUT_SIZE.key, "22"),
            (KOBO_LAYOUT_LINE_HEIGHT.key, "1.35"),
            (KOBO_LAYOUT_MARGINS.key, "3"),
            (KOBO_LAYOUT_ALIGNMENT.key, "justify"),
        ] {
            library.set_setting(key, Some(value)).unwrap();
        }
        assert_eq!(
            saved_layout(&library),
            Layout {
                font_family: Some("Georgia".into()),
                font_size: Some(22),
                line_height: Some(1.35),
                margins: Some(3),
                alignment: Some(Alignment::Justify),
            }
        );
    }

    #[test]
    fn a_saved_spacing_nickel_does_not_offer_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for value in ["NaN", "inf", "99", "wide"] {
            library
                .set_setting(KOBO_LAYOUT_LINE_HEIGHT.key, Some(value))
                .unwrap();
            assert!(saved_layout(&library).is_empty(), "{value}");
        }
    }
}
