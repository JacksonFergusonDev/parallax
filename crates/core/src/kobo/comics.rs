//! Comics on a Kobo: preparing them as fixed-layout KEPUBs, estimating their
//! size, and telling when a copy is out of date.

use parallax_comic::prepare::{Prepared, prepare};
use parallax_convert::Converter;
use parallax_device::ScreenSource;
use parallax_device_kobo::KoboDevice;
use parallax_library::{Book, Format, Library};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::comics::ComicTarget;

/// How comics are prepared for this Kobo's screen.
pub(crate) fn target(
    library: &Library,
    device: &KoboDevice,
) -> parallax_library::Result<ComicTarget> {
    ComicTarget::for_screen(library, device.version().screen(device.mount()))
}

/// A hash of what shapes the prepared file. A guessed screen (from cover
/// sizes, or assumed) can change as Nickel makes more covers, so only a
/// known model's screen counts; otherwise only the settings do.
pub(crate) fn fingerprint(target: &ComicTarget, book: &Book) -> String {
    let options = target.options(book);
    // Revision 6 adds chapter navigation and descriptions to KEPUBs.
    let revision = "comic-kepub-6";
    let encoded = if target.source == ScreenSource::Model {
        serde_json::to_vec(&(revision, target.profile, options))
    } else {
        serde_json::to_vec(&(revision, "guessed-screen", options))
    }
    .expect("comic settings only contain integers, booleans and enums");
    Sha256::digest(encoded)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn prepare_kepub(
    target: &ComicTarget,
    library: &Library,
    book: &Book,
    converter: &dyn Converter,
    progress: impl FnMut(usize, usize),
) -> Result<Prepared, String> {
    ComicTarget::with_metadata(library, book, |metadata| {
        prepare(
            &library.book_file(book.id),
            metadata,
            target.profile,
            target.options(book),
            converter,
            progress,
        )
    })
}

#[derive(Debug, Serialize)]
pub struct TransferEstimate {
    pub bytes: u64,
    pub free: u64,
    pub width: u32,
    pub height: u32,
    pub source: ScreenSource,
}

/// Approximate transfer size when the batch contains comics. The final
/// output is measured again just before each write.
pub fn estimate(
    library: &Library,
    device: &KoboDevice,
    ids: &[i64],
) -> Result<Option<TransferEstimate>, String> {
    let books = ids
        .iter()
        .map(|&id| library.book(id))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if !books.iter().any(|b| b.format == Format::Cbz) {
        return Ok(None);
    }
    let target = target(library, device).map_err(|e| e.to_string())?;
    let bytes = books
        .iter()
        .map(|b| {
            if b.format == Format::Cbz {
                target.estimate(b)
            } else {
                b.file_size
            }
        })
        .fold(0, u64::saturating_add);
    Ok(Some(TransferEstimate {
        bytes,
        free: device.free_bytes().map_err(|e| e.to_string())?,
        width: target.profile.width,
        height: target.profile.height,
        source: target.source,
    }))
}

/// Whether a comic's copy on the Kobo is a KEPUB Parallax prepared, rather
/// than the original archive (a comic added from the Kobo).
fn is_prepared_copy(device_path: &str) -> bool {
    device_path.to_ascii_lowercase().ends_with(".kepub.epub")
}

/// Whether `book`'s copy at `device_path` is a comic on the Kobo as its
/// original archive. Only its details can be updated in place: a prepared
/// copy would need a new path, and Nickel would treat it as a new book.
pub fn is_original_comic(book: &parallax_library::Book, device_path: &str) -> bool {
    book.format == parallax_library::Format::Cbz && !is_prepared_copy(device_path)
}

pub(crate) fn check_space(device: &KoboDevice, path: &std::path::Path) -> Result<u64, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let free = device.free_bytes().map_err(|e| e.to_string())?;
    if bytes > free {
        return Err(format!(
            "Not enough free space on the Kobo ({bytes} bytes needed, {free} available)"
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use parallax_comic::prepare::Options;

    #[test]
    fn options_added_while_off_keep_fingerprints_of_existing_copies() {
        // The serialised form fingerprints were made from before `dither`.
        let before =
            r#"{"spreads":"split","crop":false,"autocontrast":false,"upscale":false,"rtl":true}"#;
        let options = Options {
            rtl: true,
            ..Options::default()
        };
        assert_eq!(serde_json::to_string(&options).unwrap(), before);
        for changed in [
            Options {
                dither: true,
                ..options
            },
            Options {
                colour_separation: 150,
                ..options
            },
            Options {
                colour_contrast: false,
                ..options
            },
            Options {
                midtone_darkening: 0,
                ..options
            },
        ] {
            assert_ne!(serde_json::to_string(&changed).unwrap(), before);
        }
    }
}
