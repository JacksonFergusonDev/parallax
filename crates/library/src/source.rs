//! A book as it is at one moment, to export or send without the library.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::Duration;
use parallax_epub::{Cover, Epub};
use parallax_types::{BookId, ContentId, DevicePath, DeviceSerial, FileHash, Timestamp};
use rusqlite::{OptionalExtension, params};

use crate::error::io_err;
use crate::holds::FileHold;
use crate::time::{predate_reports, sent_stamp, write_transaction};
use crate::{Book, Error, Format, Library, Result, comics};

/// Gives a replacement for a cover being exported, or `None` to keep it;
/// see [`BookSource::export`].
pub type AdjustCover<'a> = &'a dyn Fn(&Cover) -> Option<Cover>;

/// What writing a copy of a book needs: its details and custom cover as they
/// were when it was read, and its file, which stays put until this is dropped.
#[derive(Debug)]
pub struct BookSource {
    pub book: Book,
    version: BookVersion,
    file: PathBuf,
    custom_cover_file: PathBuf,
    custom_cover: Option<Vec<u8>>,
    _hold: FileHold,
}

/// Which state of a book a copy was made from, for [`Library::record_sent`].
#[derive(Debug, Clone)]
pub struct BookVersion {
    id: BookId,
    /// An older version can reuse an id, so the file says whether it's still the same book.
    hash: FileHash,
    modified_at: Timestamp,
    read_at: Timestamp,
}

/// A book chosen for later. Its id alone would do within this process, as long
/// as [`Library::hold_ids`] is held, but an older version running beside it
/// could remove the book and add a second under its id meanwhile. The file tells
/// them apart: it never changes, unlike a book's details.
#[derive(Debug, Clone)]
pub struct BookKey {
    pub id: BookId,
    /// `None` if there was no such book.
    hash: Option<FileHash>,
}

impl BookSource {
    pub fn version(&self) -> BookVersion {
        self.version.clone()
    }

    /// The unmodified original: `book.epub`, or `book.cbz` for comics.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The cover chosen in place of the book's own, as a JPEG.
    pub fn custom_cover(&self) -> Option<&[u8]> {
        self.custom_cover.as_deref()
    }

    /// The best image of the book's current cover: the custom one if set, else
    /// the EPUB's own. Not the grid thumbnail, which is much smaller.
    pub fn cover(&self) -> Result<Option<Vec<u8>>> {
        if let Some(custom) = &self.custom_cover {
            return Ok(Some(custom.clone()));
        }
        if self.book.format == Format::Cbz {
            return comics::cover_page(&self.file).map(Some);
        }
        Ok(Epub::open(&self.file)?.cover()?.map(|c| c.data))
    }

    /// Writes the book with its library metadata (and custom cover) applied to
    /// `out`. Comics get a CBZ with their metadata in its ComicInfo.xml.
    ///
    /// The EPUB's cover (the custom one if set, else its own) is passed through
    /// `adjust`, which returns a replacement or `None` to keep it. A
    /// replacement must keep the cover's media type so it is swapped in place.
    /// Comics are exported unchanged.
    pub fn export(&self, out: &Path, adjust: Option<AdjustCover<'_>>) -> Result<()> {
        let book = &self.book;
        if book.format == Format::Cbz {
            return comics::export(book, &self.file, out);
        }
        let mut epub = Epub::open(&self.file)?;
        if book.repaired {
            epub = epub.repaired()?;
        }
        let custom = if book.custom_cover {
            let jpeg = self
                .custom_cover
                .as_ref()
                .ok_or_else(|| io_err(&self.custom_cover_file, io::ErrorKind::NotFound.into()))?;
            Some(match epub.cover_media_type().as_deref() {
                // Match a PNG original so it is replaced in place.
                Some("image/png") => Cover {
                    data: reencode(jpeg, image::ImageFormat::Png)?,
                    media_type: "image/png".into(),
                },
                _ => Cover {
                    data: jpeg.clone(),
                    media_type: "image/jpeg".into(),
                },
            })
        } else {
            None
        };
        let cover = match adjust {
            Some(adjust) => {
                // An unreadable cover of the EPUB's own is left as it is.
                let own = custom
                    .is_none()
                    .then(|| epub.cover().ok().flatten())
                    .flatten();
                custom.as_ref().or(own.as_ref()).and_then(adjust).or(custom)
            }
            None => custom,
        };
        epub.write(&book.edit(), cover.as_ref(), out)?;
        Ok(())
    }

    /// Counts a comic's spreads from its page headers.
    pub fn comic_spreads(&self) -> Result<usize> {
        if self.book.format != Format::Cbz {
            return Err(Error::NotAComic(self.book.id));
        }
        comics::spreads(&self.file)
    }
}

impl Library {
    /// The book as it is now, with its file held so it can be read after the
    /// library is let go.
    pub fn source(&self, id: BookId) -> Result<BookSource> {
        let book = self.book(id)?;
        let hash = self
            .conn
            .query_row("SELECT file_hash FROM books WHERE id = ?1", [id], |r| {
                r.get(0)
            })?;
        let custom_cover_file = self.custom_cover_file(id);
        // Read now: unlike the book's file, it can be replaced at any time.
        let custom_cover = custom_cover_file
            .is_file()
            .then(|| fs::read(&custom_cover_file))
            .transpose()
            .map_err(|e| io_err(&custom_cover_file, e))?;
        Ok(BookSource {
            version: BookVersion {
                id,
                hash,
                modified_at: book.modified_at.clone(),
                read_at: sent_stamp(Some(&book.modified_at)),
            },
            file: self.book_file(id),
            custom_cover_file,
            custom_cover,
            book,
            _hold: self.hold_files(vec![id]),
        })
    }

    /// The best image of the book's current cover; see [`BookSource::cover`].
    pub fn cover_source(&self, id: BookId) -> Result<Option<Vec<u8>>> {
        self.source(id)?.cover()
    }

    /// Writes the book with its current library metadata (and custom cover)
    /// applied to `out`; see [`BookSource::export`].
    pub fn export(&self, id: BookId, out: &Path) -> Result<Book> {
        let source = self.source(id)?;
        source.export(out, None)?;
        Ok(source.book)
    }

    /// Notes which book has this id now, for [`Library::source_of`].
    pub fn key(&self, id: BookId) -> BookKey {
        let hash = self
            .conn
            .query_row("SELECT file_hash FROM books WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .ok();
        BookKey { id, hash }
    }

    /// [`Library::source`] of the book `key` was made for, as it is now, edits
    /// included. If its id has gone to another book, it's as good as gone.
    pub fn source_of(&self, key: &BookKey) -> Result<BookSource> {
        let source = self.source(key.id)?;
        if key.hash.as_ref() != Some(&source.version.hash) {
            return Err(Error::NotFound(key.id));
        }
        Ok(source)
    }

    /// Records the copy of `version` now on a device. The copy counts as sent
    /// when the book was read for it, not now, so an edit made since shows it
    /// as out of date. A book that has gone since gets no record, and this
    /// returns false: the copy is then on the device as if the book had been
    /// removed after it was sent.
    pub fn record_sent(
        &self,
        version: &BookVersion,
        device_serial: &DeviceSerial,
        device_path: &DevicePath,
        content_id: &ContentId,
        comic_profile: Option<&str>,
    ) -> Result<bool> {
        let tx = write_transaction(&self.conn)?;
        let current: Option<(FileHash, Timestamp)> = self
            .conn
            .query_row(
                "SELECT file_hash, modified_at FROM books WHERE id = ?1",
                [version.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((_, modified_at)) = current.filter(|(hash, _)| *hash == version.hash) else {
            return Ok(false);
        };
        // An edit the clock doesn't put after the read, such as one undone by
        // going back to a snapshot, still leaves the copy out of date.
        let sent_at = if modified_at != version.modified_at && modified_at <= version.read_at {
            just_before(&modified_at).unwrap_or_else(|| version.modified_at.clone())
        } else {
            version.read_at.clone()
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO device_copies
                 (book_id, device_serial, device_path, content_id, sent_at, comic_profile)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                version.id,
                device_serial,
                device_path,
                content_id,
                sent_at,
                comic_profile
            ],
        )?;
        predate_reports(&self.conn, version.id, device_serial, &sent_at)?;
        tx.commit()?;
        Ok(true)
    }
}

fn reencode(data: &[u8], format: image::ImageFormat) -> Result<Vec<u8>> {
    let img = image::load_from_memory(data).map_err(|e| Error::BadImage(e.to_string()))?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format)
        .map_err(|e| Error::BadImage(e.to_string()))?;
    Ok(out.into_inner())
}

fn just_before(time: &Timestamp) -> Option<Timestamp> {
    Some(Timestamp::millis(
        time.moment()? - Duration::milliseconds(1),
    ))
}
