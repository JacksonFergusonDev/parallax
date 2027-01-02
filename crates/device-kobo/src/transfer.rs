//! Copying books onto the device and ejecting it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::KoboDevice;
use crate::db::onboard_content_id;
use crate::error::{Error, Result};
use crate::state::{BookChange, DeviceOp, LogEntry, Record};
use parallax_types::{BookId, ContentId, DevicePath};

/// Folder sideloaded books go into, matching calibre's KoboTouch layout.
pub const BOOKS_DIR: &str = "KEpub";

#[derive(Debug, Clone)]
pub struct SentBook {
    /// Path relative to the mount point, `/`-separated.
    pub path: DevicePath,
    /// The `ContentID` Nickel will give the book when it imports it.
    pub content_id: ContentId,
    pub bytes: u64,
}

impl KoboDevice {
    /// Bytes available to a new file on the mounted volume.
    pub fn free_bytes(&self) -> Result<u64> {
        parallax_device::available_space(self.mount()).map_err(|e| io_err(self.mount(), e))
    }

    /// Copies `src` to `dest` (relative to the mount point). Writes to a
    /// temporary name first so an interrupted copy never leaves a half-written
    /// book where Nickel would import it, then removes the `._*` AppleDouble
    /// files macOS creates on FAT32 for every new file and folder.
    pub fn send_file(&self, src: &Path, dest: &DevicePath) -> Result<SentBook> {
        self.send_file_for(src, dest, None)
    }

    /// [`KoboDevice::send_file`] for a desktop library book, so `/.parallax/`
    /// records which library book the copy came from.
    pub fn send_file_for(
        &self,
        src: &Path,
        dest: &DevicePath,
        library_book: Option<BookId>,
    ) -> Result<SentBook> {
        self.send_file_with_progress(src, dest, library_book, |_, _| {})
    }

    /// As for `send_file_for`, reporting the bytes written to the temporary file.
    pub fn send_file_with_progress(
        &self,
        src: &Path,
        dest: &DevicePath,
        library_book: Option<BookId>,
        progress: impl FnMut(u64, u64),
    ) -> Result<SentBook> {
        self.check_writable()?;
        if self.mount().join(dest).exists() {
            return Err(Error::AlreadyOnDevice(dest.clone()));
        }
        let sent = self.write_file_with_progress(src, dest, progress)?;
        self.record(Record {
            entries: vec![LogEntry::new(DeviceOp::Send).ids([sent.content_id.clone()])],
            books: BookChange::written(dest, src, library_book)
                .into_iter()
                .collect(),
        });
        Ok(sent)
    }

    /// Like [`KoboDevice::send_file`] but overwrites an existing book at
    /// `dest` in one rename, so the path (and Nickel's `ContentID`, which
    /// carries reading progress) stays the same.
    /// Only called inside a [`crate::DeviceWriter`] session, which has
    /// already checked the Kobo may be changed.
    pub(crate) fn replace_file(
        &self,
        src: &Path,
        dest: &DevicePath,
        progress: impl FnMut(u64, u64),
    ) -> Result<SentBook> {
        let target = self.mount().join(dest);
        if !target.is_file() {
            return Err(Error::Io {
                path: target,
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "book is not on the device",
                ),
            });
        }
        self.write_file_with_progress(src, dest, progress)
    }

    pub(crate) fn write_file(&self, src: &Path, dest: &DevicePath) -> Result<SentBook> {
        self.write_file_with_progress(src, dest, |_, _| {})
    }

    fn write_file_with_progress(
        &self,
        src: &Path,
        dest: &DevicePath,
        progress: impl FnMut(u64, u64),
    ) -> Result<SentBook> {
        self.check_connected()?;
        let target = self.mount().join(dest);
        let parent = target.parent().unwrap_or(self.mount());
        let mut created_dirs: Vec<&Path> = parent
            .ancestors()
            .take_while(|d| *d != self.mount() && !d.exists())
            .collect();
        fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        created_dirs.reverse();
        let file_name = target.file_name().unwrap_or_default().to_string_lossy();
        let partial = parent.join(format!(".{file_name}.parallax-part"));

        let (bytes, expected) = copy_plain_with_progress(src, &partial, progress)?;
        if bytes != expected {
            let _ = fs::remove_file(&partial);
            remove_apple_double(&partial);
            return Err(Error::IncompleteCopy {
                path: target,
                expected,
                written: bytes,
            });
        }
        fs::rename(&partial, &target).map_err(|e| {
            let _ = fs::remove_file(&partial);
            remove_apple_double(&partial);
            io_err(&target, e)
        })?;
        remove_apple_double(&target);
        for dir in created_dirs {
            remove_apple_double(dir);
        }
        self.disable_indexing();

        Ok(SentBook {
            content_id: onboard_content_id(dest),
            path: dest.clone(),
            bytes,
        })
    }

    /// Unmounts the volume so Nickel imports new books.
    pub fn eject(&self) -> Result<()> {
        parallax_device::eject_volume(self.mount()).map_err(|e| Error::Eject(e.to_string()))
    }

    /// Stops Spotlight from indexing the volume (and littering it with
    /// `.Spotlight-V100`). Best effort; macOS only.
    #[cfg(target_os = "macos")]
    fn disable_indexing(&self) {
        let marker = self.mount().join(".metadata_never_index");
        if !marker.exists() && File::create(&marker).is_ok() {
            remove_apple_double(&marker);
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[allow(clippy::unused_self, reason = "macOS implementation uses self")]
    fn disable_indexing(&self) {}
}

/// macOS attaches `com.apple.provenance` to every file a process creates and
/// it cannot be removed; on FAT32 that becomes a `._<name>` companion file.
/// Deleting the companion is safe and it is not recreated (verified on the
/// reference Kobo, see engineering/device-notes.md).
pub(crate) fn remove_apple_double(path: &Path) {
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        let mut companion = std::ffi::OsString::from("._");
        companion.push(name);
        let _ = fs::remove_file(parent.join(companion));
    }
}

/// Streams bytes only: no xattrs, ACLs or resource forks. `fs::copy` uses
/// `fcopyfile` on macOS, which would copy extended attributes.
pub(crate) fn copy_plain(src: &Path, dest: &Path) -> Result<u64> {
    copy_plain_with_progress(src, dest, |_, _| {}).map(|(written, _)| written)
}

pub(crate) fn copy_plain_with_progress(
    src: &Path,
    dest: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<(u64, u64)> {
    let source = File::open(src).map_err(|e| io_err(src, e))?;
    let total = source.metadata().map_err(|e| io_err(src, e))?.len();
    let mut reader = BufReader::with_capacity(1 << 20, source);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| io_err(dest, e))?;
    let mut written = 0;
    progress(0, total);
    let mut last = Instant::now();
    let result = (|| {
        loop {
            let chunk = reader.fill_buf().map_err(|e| io_err(src, e))?;
            if chunk.is_empty() {
                break;
            }
            file.write_all(chunk).map_err(|e| io_err(dest, e))?;
            let size = chunk.len();
            reader.consume(size);
            written += size as u64;
            if written == total || last.elapsed() >= Duration::from_millis(100) {
                progress(written, total);
                last = Instant::now();
            }
        }
        file.sync_all().map_err(|e| io_err(dest, e))?;
        Ok((written, total))
    })();
    drop(file);
    result.inspect_err(|_| {
        // Only remove a file we created. Another writer may own an existing one.
        let _ = fs::remove_file(dest);
        remove_apple_double(dest);
    })
}

/// A FAT32-safe file name built from `name`. calibre's KoboTouch makes similar
/// substitutions; `:` in particular is common in titles.
pub fn device_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned
        .trim()
        .trim_end_matches(['.', ' '])
        .trim_start_matches('.');
    // FAT32 allows 255 UTF-16 units per name; leave room for the extension.
    let mut out = String::new();
    for c in trimmed.chars() {
        if out.encode_utf16().count() + c.len_utf16() > 180 {
            break;
        }
        out.push(c);
    }
    let mut out = out
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if out.is_empty() {
        return "book".to_owned();
    }
    parallax_paths::avoid_windows_reserved_name(&mut out);
    out
}

/// KCC's KOBO_TOUCH_DRIVER_REGEX (comic2ebook.py, v13.0.0, ISC). Kobo
/// applies the restriction to each component below the device's mount point.
/// Comics go through this before [`device_file_name`]; books only through
/// that. Changing either would give copies already on a Kobo a new path.
pub fn safe_kobo_component(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if r#"/\?%*:;|"'><$!"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut out = cleaned
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    parallax_paths::avoid_windows_reserved_name(&mut out);
    out
}

fn io_err(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: PathBuf::from(path),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitises_names_for_fat32() {
        assert_eq!(
            device_file_name("A Game of Thrones: Book 1"),
            "A Game of Thrones_ Book 1"
        );
        assert_eq!(device_file_name("  .hidden?. "), "hidden_");
        assert_eq!(device_file_name("..."), "book");
        assert!(device_file_name(&"x".repeat(400)).len() <= 180);
    }

    #[test]
    fn trims_trailing_dots_and_spaces_after_truncation() {
        let with_dot = format!("{}.tail", "a".repeat(179));
        assert_eq!(device_file_name(&with_dot), "a".repeat(179));
        let with_space = format!("{} tail", "a".repeat(179));
        assert_eq!(device_file_name(&with_space), "a".repeat(179));
    }

    #[test]
    fn avoids_windows_reserved_device_names() {
        assert_eq!(device_file_name("CON"), "CON_");
        assert_eq!(device_file_name("nul"), "nul_");
        assert_eq!(device_file_name("COM1.part"), "COM1_.part");
        assert_eq!(device_file_name("LPT9 .vol"), "LPT9 _.vol");
        for sample in ["CON", "PRN", "AUX", "NUL", "COM3", "LPT1.foo"] {
            assert!(!parallax_paths::is_windows_reserved_name(
                &device_file_name(sample)
            ));
        }
    }

    #[test]
    fn safe_kobo_component_guards_reserved_names_and_trailing_dots() {
        assert_eq!(safe_kobo_component("S! <V>/ $3"), "S_ _V__ _3");
        assert_eq!(safe_kobo_component("Volume 1. "), "Volume 1");
        assert_eq!(safe_kobo_component("CON"), "CON_");
        assert_eq!(safe_kobo_component("nul.cbz"), "nul_.cbz");
        assert_eq!(safe_kobo_component("COM4   "), "COM4_");
        assert_eq!(safe_kobo_component("LPT2.v1"), "LPT2_.v1");
        assert!(!parallax_paths::is_windows_reserved_name(
            &safe_kobo_component("PRN")
        ));
    }
}
