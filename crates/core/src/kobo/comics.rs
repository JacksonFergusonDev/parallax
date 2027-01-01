//! Comics on a Kobo: preparing them as fixed-layout KEPUBs, estimating their
//! size, and telling when a copy is out of date.

use parallax_comic::prepare::{Prepared, prepare};
use parallax_convert::Converter;
use parallax_device::{DeviceKind, ScreenSource};
use parallax_device_kobo::KoboDevice;
use parallax_library::{Book, BookSource, Format, LibraryHandle};
use parallax_types::{BookId, DevicePath};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::comics::ComicTarget;
use crate::kobo::Error;
use crate::transfer::SendError;

/// How comics are prepared for this Kobo's screen.
pub(crate) fn target(
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
) -> parallax_library::Result<ComicTarget> {
    let screen = device.version().screen(device.mount());
    library.with(|library| ComicTarget::for_screen(library, screen))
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
    source: &BookSource,
    converter: &dyn Converter,
    progress: impl FnMut(usize, usize),
) -> Result<Prepared, SendError> {
    ComicTarget::with_metadata(source, |metadata| {
        prepare(
            source.file(),
            metadata,
            target.profile,
            target.options(&source.book),
            converter,
            progress,
        )
    })
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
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
    library: &mut impl LibraryHandle,
    device: &KoboDevice,
    ids: &[BookId],
) -> Result<Option<TransferEstimate>, Error> {
    let books = library.with(|library| {
        ids.iter()
            .map(|&id| library.book(id))
            .collect::<Result<Vec<_>, _>>()
    })?;
    if !books.iter().any(|b| b.format == Format::Cbz) {
        return Ok(None);
    }
    let target = target(library, device)?;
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
        free: device.free_bytes()?,
        width: target.profile.width,
        height: target.profile.height,
        source: target.source,
    }))
}

/// Whether a comic's copy on the Kobo is a KEPUB Parallax prepared, rather
/// than the original archive (a comic added from the Kobo).
fn is_prepared_copy(device_path: &DevicePath) -> bool {
    device_path
        .as_str()
        .to_ascii_lowercase()
        .ends_with(".kepub.epub")
}

/// Whether `book`'s copy at `device_path` is a comic on the Kobo as its
/// original archive. Only its details can be updated in place: a prepared
/// copy would need a new path, and Nickel would treat it as a new book.
pub(crate) fn is_original_comic(book: &parallax_library::Book, device_path: &DevicePath) -> bool {
    book.format == parallax_library::Format::Cbz && !is_prepared_copy(device_path)
}

pub(crate) fn check_space(device: &KoboDevice, path: &std::path::Path) -> Result<u64, SendError> {
    let bytes = std::fs::metadata(path)?.len();
    let free = device.free_bytes()?;
    if bytes > free {
        return Err(SendError::NotEnoughSpace {
            device: DeviceKind::Kobo,
            needed: bytes,
            free,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use parallax_comic::prepare::Options;
    use parallax_device::Screen;
    use parallax_library::{Direction, ImportOutcome, Library};

    use super::*;
    use crate::settings::{
        COMIC_AUTOCONTRAST, COMIC_COLOUR_CONTRAST, COMIC_COLOUR_SEPARATION, COMIC_CROP,
        COMIC_DITHER, COMIC_MIDTONE_DARKENING, COMIC_SPREADS, COMIC_UPSCALE,
    };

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

    #[test]
    fn fingerprints_match_copies_already_on_kobos() {
        // Parallax recorded these with copies already sent. If one changes,
        // every copy like it shows as out of date.
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::open(dir.path()).unwrap();
        // The book gives only its reading direction, so any book will do.
        let epub =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
        let ImportOutcome::Added { mut book, .. } = library.import(&epub).unwrap() else {
            panic!()
        };
        let model = Screen {
            width: 1264,
            height: 1680,
            colour: false,
            source: ScreenSource::Model,
        };
        let guessed = Screen {
            source: ScreenSource::Covers,
            ..model
        };
        let hash = |library: &Library, screen, book: &Book| {
            fingerprint(&ComicTarget::for_screen(library, screen).unwrap(), book)
        };

        assert_eq!(
            hash(&library, model, &book),
            "6026e32c940cef512cfa2c5c0c0e2d0f94ec4b8f190a2df1d8e6d49a08cbb63b"
        );
        assert_eq!(
            hash(&library, guessed, &book),
            "282a14c425ba6e9d28d5864915b2f48fdb1596d1ace3a35601080cf6b8eeee69"
        );
        // A guess can change between connections, so its size doesn't count.
        let other_guess = Screen {
            width: 1072,
            height: 1448,
            colour: true,
            source: ScreenSource::Assumed,
        };
        assert_eq!(
            hash(&library, other_guess, &book),
            hash(&library, guessed, &book)
        );

        // Every setting away from its default, right to left, in colour.
        for (key, value) in [
            (COMIC_SPREADS.key, "whole_then_halves"),
            (COMIC_CROP.key, "on"),
            (COMIC_AUTOCONTRAST.key, "on"),
            (COMIC_UPSCALE.key, "on"),
            (COMIC_DITHER.key, "off"),
            (COMIC_COLOUR_SEPARATION.key, "150"),
            (COMIC_COLOUR_CONTRAST.key, "off"),
            (COMIC_MIDTONE_DARKENING.key, "50"),
        ] {
            library.set_setting(key, Some(value)).unwrap();
        }
        book.direction = Direction::Rtl;
        let colour = Screen {
            colour: true,
            ..model
        };
        assert_eq!(
            hash(&library, colour, &book),
            "1a24a2f02e1d28740999d50ddcb020c7b5df770fb2ff2988de58508eef097ebd"
        );
        assert_eq!(
            hash(&library, guessed, &book),
            "b7e97288d7eba1d4c6dff60cb1cb58de5cd5775e160a42ab7dd41f1ebcfe3726"
        );
    }
}
