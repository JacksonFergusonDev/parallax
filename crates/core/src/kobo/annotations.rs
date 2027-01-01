//! Copying highlights, notes and bookmarks from a Kobo into the library.

use parallax_device_kobo::{AnnotationKind, KoboDevice};
use parallax_library::LibraryHandle;

/// Copies highlights, notes and bookmarks for library books on `device` into
/// the library, and backs up Adobe `.annot` files to
/// `<library>/annotation-files/<serial>/`. Only reads the device. Returns how
/// many annotations were new, changed or removed on the device.
pub fn sync_annotations(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_device_kobo::Result<usize> {
    let serial = device.version().serial.clone();
    // Held so that no book here goes, or gives its id to another, before its
    // annotations are saved.
    let (copies, _hold) = library.with(|library| {
        let copies = library.device_copies(&serial).unwrap_or_default();
        let ids = copies.iter().map(|copy| copy.book_id).collect();
        (copies, library.hold_files(ids))
    });
    if copies.is_empty() {
        return Ok(0);
    }
    let all = device.open_db()?.annotations(None)?;
    let mut changed = 0;
    for copy in &copies {
        use parallax_epub::positions::{KoboHighlight, KoboSpanPoint, kobo_highlight_locations};

        let mut annotations: Vec<_> = all
            .iter()
            .filter(|a| a.book == copy.content_id)
            .map(|a| (a, None))
            .collect();
        let anchors: Vec<_> = annotations
            .iter()
            .enumerate()
            .filter_map(|(index, (a, _))| {
                let range = a.span_range.as_ref()?;
                let text = a.text.as_deref()?;
                if !matches!(a.kind, AnnotationKind::Highlight | AnnotationKind::Note) {
                    return None;
                }
                Some((
                    index,
                    KoboHighlight {
                        chapter: &range.chapter,
                        start: KoboSpanPoint {
                            span: &range.start,
                            offset: range.start_offset,
                        },
                        end: KoboSpanPoint {
                            span: &range.end,
                            offset: range.end_offset,
                        },
                        text,
                    },
                ))
            })
            .collect();
        let (indices, highlights): (Vec<_>, Vec<_>) = anchors.into_iter().unzip();
        if !highlights.is_empty()
            && let Ok(locations) = kobo_highlight_locations(
                &library.with(|library| library.book_file(copy.book_id)),
                &device.mount().join(&copy.device_path),
                &highlights,
            )
        {
            for (index, location) in indices.into_iter().zip(locations) {
                annotations[index].1 = location;
            }
        }
        let items: Vec<_> = annotations
            .into_iter()
            .map(|(a, reader_location)| parallax_library::Annotation {
                id: a.id.clone(),
                device_serial: serial.clone(),
                kind: match a.kind {
                    AnnotationKind::Highlight => "highlight",
                    AnnotationKind::Note => "note",
                    AnnotationKind::Bookmark => "bookmark",
                    AnnotationKind::Markup => "markup",
                }
                .to_owned(),
                text: a.text.clone(),
                note: a.note.clone(),
                chapter: a.chapter.clone(),
                position: a.position,
                created: a.created.clone(),
                modified: a.modified.clone(),
                on_device: true,
                reader_location,
            })
            .collect();
        changed += library
            .with(|library| library.sync_annotations(copy.book_id, &serial, &items))
            .unwrap_or(0);
    }
    let backup = library
        .with(|library| library.root().join("annotation-files"))
        .join(serial.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
    for (rel, path) in device.annotation_files() {
        let dest = backup.join(&rel);
        let same = std::fs::read(&dest).ok() == std::fs::read(&path).ok();
        if !same {
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::copy(&path, &dest);
        }
    }
    Ok(changed)
}
