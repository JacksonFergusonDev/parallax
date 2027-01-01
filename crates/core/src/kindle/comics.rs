//! Comics on a Kindle, as fixed-layout AZW3.

use parallax_comic::prepare::{Prepared, Spreads, prepare_as};
use parallax_convert::Converter;
use parallax_device_kindle::KindleDevice;
use parallax_library::{Book, Library};

use crate::comics::ComicTarget;
use crate::transfer::SendError;

/// How comics are prepared for this Kindle's screen: the same page
/// preparation as for a Kobo, with every page as JPEG for the AZW3.
pub(crate) fn target(
    library: &Library,
    device: &KindleDevice,
) -> parallax_library::Result<ComicTarget> {
    let mut target = ComicTarget::for_screen(library, device.info().screen)?;
    target.options.jpeg = true;
    Ok(target)
}

/// Prepares a comic as a fixed-layout AZW3 for a Kindle: the prepared
/// EPUB goes through `converter` (EPUB to AZW3, as for books), then
/// gains KindleGen's comic header records.
pub(crate) fn prepare_azw3(
    target: &ComicTarget,
    library: &Library,
    book: &Book,
    converter: &dyn Converter,
    progress: impl FnMut(usize, usize),
) -> Result<Prepared, SendError> {
    let options = target.options(book);
    let layout = parallax_device_kindle::mobi::FixedLayout {
        width: target.profile.width,
        height: target.profile.height,
        rtl: options.rtl,
        portrait: options.spreads != Spreads::KeepWhole,
    };
    ComicTarget::with_metadata(library, book, |metadata| {
        prepare_as(
            &library.book_file(book.id),
            metadata,
            target.profile,
            options,
            "comic.azw3",
            |epub, out| {
                converter.convert(epub, out)?;
                let azw3 = std::fs::read(out)?;
                let fixed = parallax_device_kindle::mobi::with_fixed_layout(&azw3, &layout)
                    .ok_or_else(|| parallax_convert::Error::Amazon {
                        input: epub.to_path_buf(),
                        message: "the AZW3 has no header to mark as fixed layout".into(),
                    })?;
                std::fs::write(out, fixed)?;
                Ok(())
            },
            progress,
        )
    })
}
