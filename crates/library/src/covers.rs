//! Books' covers: choosing one, going back to the book's own, and the
//! thumbnails for the grid.

use std::fs;
use std::io;
use std::path::PathBuf;

use parallax_epub::Epub;
use parallax_types::BookId;
use rusqlite::params;
use serde::Serialize;

use crate::error::io_err;
use crate::time::{edit_stamp, write_transaction};
use crate::{Book, Error, FileHold, Format, Library, Result, comics};

const COVER_HEIGHT: u32 = 600;
/// Custom covers are stored at most this tall: the Kobo Libra 2's screen
/// height, which is also the tallest current Kobo screen.
pub const CUSTOM_COVER_MAX_HEIGHT: u32 = 1680;
/// Below this height a cover looks soft on current Kobos; the cover picker
/// uses the same line.
const SMALL_COVER_HEIGHT: u32 = 1200;

/// How well a cover will fill an e-reader's screen.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CoverQuality {
    /// Visibly soft or pixellated.
    Low,
    /// Slightly soft on the sharpest screens.
    Decent,
    /// At least as tall as the tallest current Kobo screen.
    Excellent,
}

impl CoverQuality {
    pub fn of_height(height: u32) -> Self {
        match height {
            h if h >= CUSTOM_COVER_MAX_HEIGHT => Self::Excellent,
            h if h >= SMALL_COVER_HEIGHT => Self::Decent,
            _ => Self::Low,
        }
    }
}

impl Library {
    /// Width and height of the cover sent to devices: the custom one if set,
    /// else the EPUB's own.
    pub fn cover_size(&self, id: BookId) -> Option<(u32, u32)> {
        self.book_files(id).cover_size()
    }

    /// A book's file, held for reading it on other threads and without the
    /// library.
    pub fn book_files(&self, id: BookId) -> BookFiles {
        let custom_cover = self.custom_cover_file(id);
        BookFiles {
            book: self.book_file(id),
            has_custom_cover: custom_cover.is_file(),
            custom_cover_size: image::image_dimensions(&custom_cover).ok(),
            _hold: self.hold_files(vec![id]),
        }
    }

    pub fn cover_file(&self, id: BookId) -> Option<PathBuf> {
        let path = self.book_dir(id).join("cover.jpg");
        path.is_file().then_some(path)
    }

    /// Uses `image` (any common format) as the book's cover from now on.
    pub fn set_cover(&mut self, id: BookId, image: &[u8]) -> Result<Book> {
        self.book(id)?;
        self.store_cover(id, &CoverImage::read(image)?, false)
    }

    /// Makes `cover` the book's cover. `upscaled` remembers that it's the
    /// upscaler's work.
    pub fn store_cover(&mut self, id: BookId, cover: &CoverImage, upscaled: bool) -> Result<Book> {
        self.book(id)?;
        let path = self.custom_cover_file(id);
        fs::write(&path, &cover.jpeg).map_err(|e| io_err(&path, e))?;
        let thumb = self.book_dir(id).join("cover.jpg");
        let has_thumb = cover
            .thumbnail
            .as_ref()
            .is_some_and(|jpeg| fs::write(thumb, jpeg).is_ok());
        let tx = write_transaction(&self.conn)?;
        self.conn.execute(
            "UPDATE books SET custom_cover = 1, cover_upscaled = ?1, has_cover = ?2, modified_at = ?3 WHERE id = ?4",
            params![upscaled, has_thumb, edit_stamp(&self.conn, id)?, id],
        )?;
        tx.commit()?;
        self.book(id)
    }

    /// Goes back to the cover inside the EPUB.
    pub fn reset_cover(&mut self, id: BookId) -> Result<Book> {
        self.book(id)?;
        let _ = fs::remove_file(self.custom_cover_file(id));
        let thumb = self.book_dir(id).join("cover.jpg");
        let _ = fs::remove_file(&thumb);
        let original = if self.book(id)?.format == Format::Cbz {
            comics::cover_page(&self.book_file(id)).ok()
        } else {
            Epub::open(self.book_file(id))?
                .cover()
                .ok()
                .flatten()
                .map(|c| c.data)
        };
        let has_cover = original
            .and_then(|cover| thumbnail(&cover))
            .is_some_and(|jpeg| fs::write(&thumb, jpeg).is_ok());
        let tx = write_transaction(&self.conn)?;
        self.conn.execute(
            "UPDATE books SET custom_cover = 0, cover_upscaled = 0, has_cover = ?1, modified_at = ?2 WHERE id = ?3",
            params![has_cover, edit_stamp(&self.conn, id)?, id],
        )?;
        tx.commit()?;
        self.book(id)
    }

    pub(crate) fn custom_cover_file(&self, id: BookId) -> PathBuf {
        self.book_dir(id).join("custom-cover.jpg")
    }
}

/// A book's file, which stays put until this is dropped; see
/// [`Library::book_files`].
#[derive(Debug)]
pub struct BookFiles {
    pub book: PathBuf,
    // Looked at with the library in hand, as it can be replaced at any time.
    has_custom_cover: bool,
    custom_cover_size: Option<(u32, u32)>,
    _hold: FileHold,
}

impl BookFiles {
    /// See [`Library::cover_size`].
    pub fn cover_size(&self) -> Option<(u32, u32)> {
        if self.has_custom_cover {
            return self.custom_cover_size;
        }
        if self.book.extension().is_some_and(|e| e == "cbz") {
            let mut comic = parallax_comic::Cbz::open(&self.book).ok()?;
            let index = comic.cover_index();
            return comic.page_dimensions(index).ok()?;
        }
        let cover = Epub::open(&self.book).ok()?.cover().ok()??;
        image::ImageReader::new(std::io::Cursor::new(cover.data))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()
    }
}

/// A cover chosen for a book, made ready to store: decoding and resizing one
/// takes long enough not to do it with the library in hand.
pub struct CoverImage {
    jpeg: Vec<u8>,
    thumbnail: Option<Vec<u8>>,
}

impl CoverImage {
    /// Reads `image`, in any common format.
    pub fn read(image: &[u8]) -> Result<Self> {
        let img = image::load_from_memory(image).map_err(|e| Error::BadImage(e.to_string()))?;
        let img = if img.height() > CUSTOM_COVER_MAX_HEIGHT {
            img.resize(
                u32::MAX,
                CUSTOM_COVER_MAX_HEIGHT,
                image::imageops::FilterType::Lanczos3,
            )
        } else {
            img
        };
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&img.to_rgb8())
            .map_err(|e| Error::BadImage(e.to_string()))?;
        Ok(Self {
            thumbnail: thumbnail(&jpeg),
            jpeg,
        })
    }
}

/// Decodes `data` and makes a JPEG thumbnail. `None` if the image can't be
/// decoded (the book is still imported, just without a grid cover).
pub(crate) fn thumbnail(data: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?;
    let img = if img.height() > COVER_HEIGHT {
        img.resize(
            u32::MAX,
            COVER_HEIGHT,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let mut jpeg = io::Cursor::new(Vec::new());
    img.to_rgb8()
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .ok()?;
    Some(jpeg.into_inner())
}
