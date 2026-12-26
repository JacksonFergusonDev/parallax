//! CB7 (7z) to CBZ using a pure-Rust 7z reader.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use sevenz_rust2::{ArchiveEntry, ArchiveReader, EntryDecision, Password};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::cbz::{Format, sniff};
use crate::entries::{
    Kind, MAX_COMIC_INFO_BYTES, MAX_ENTRIES, MAX_PAGE_BYTES, SkipReason, Skipped, classify,
    normalise,
};
use crate::error::{Error, Result, damaged, io};

/// Cap each 7z header and decoder dictionary at 256 MiB.
const MAX_DECODER_MEMORY_KB: usize = 256 * 1024;
/// The most a CB7 may unpack to in all. Files that are left out still have to
/// be unpacked to get past them.
const MAX_UNPACKED_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// What a conversion kept and left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub pages: usize,
    pub comic_info: bool,
    pub skipped: Vec<Skipped>,
}

/// Writes every page of a CB7 archive at `src` into a new CBZ at `dest`,
/// stored rather than compressed (images don't shrink), under the same names.
/// ComicInfo.xml comes along; other files are left out and listed. `dest`
/// appears only once it is complete.
pub fn convert_to_cbz(src: &Path, dest: &Path) -> Result<Converted> {
    sevenz_to_cbz(src, dest, MAX_UNPACKED_BYTES)
}

fn sevenz_to_cbz(src: &Path, dest: &Path, most_unpacked: u64) -> Result<Converted> {
    match sniff(src)? {
        Format::SevenZip => {}
        Format::Rar => return Err(Error::UnsupportedRar(src.to_path_buf())),
        Format::Zip => return Err(Error::NotAnArchive(src.to_path_buf())),
    }

    let file = File::open(src).map_err(io(src))?;
    let mut reader = ArchiveReader::new_with_memory_limit(
        BufReader::new(file),
        Password::empty(),
        MAX_DECODER_MEMORY_KB,
    )
    .map_err(|e| sevenz_error(src, &e))?;
    reader.set_thread_count(1);

    if reader.archive().files.len() > MAX_ENTRIES {
        return Err(Error::TooManyEntries {
            path: src.to_path_buf(),
            limit: MAX_ENTRIES,
        });
    }

    // Checked before anything is unpacked. The reader unpacks no more of an
    // entry than its declared size.
    let unpacked = reader
        .archive()
        .files
        .iter()
        .map(ArchiveEntry::size)
        .fold(0, u64::saturating_add);
    if unpacked > most_unpacked {
        return Err(Error::Damaged {
            path: src.to_path_buf(),
            message: format!("its files unpack to more than {} GiB", most_unpacked >> 30),
        });
    }

    let dir = dest.parent().unwrap_or(Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir).map_err(io(dir))?;
    let mut zip = ZipWriter::new(BufWriter::new(tmp.as_file()));
    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(false);

    let mut result = Converted {
        pages: 0,
        comic_info: false,
        skipped: Vec::new(),
    };
    let mut seen = HashSet::new();
    let mut failure: Option<Error> = None;

    let read_result = reader.for_each_entries_with_decision(|entry, data| {
        if !is_regular_file(entry) {
            return Ok(EntryDecision::Continue);
        }
        let name = normalise(entry.name());
        match classify(&name) {
            Kind::Page if seen.insert(name.to_lowercase()) => {
                if entry.size() > MAX_PAGE_BYTES {
                    failure = Some(Error::EntryTooLarge {
                        path: src.to_path_buf(),
                        name,
                        limit: MAX_PAGE_BYTES,
                    });
                    return Ok(EntryDecision::Stop);
                }
                let mut bytes = Vec::new();
                data.take(MAX_PAGE_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_PAGE_BYTES {
                    failure = Some(Error::EntryTooLarge {
                        path: src.to_path_buf(),
                        name,
                        limit: MAX_PAGE_BYTES,
                    });
                    return Ok(EntryDecision::Stop);
                }
                if let Err(e) = zip
                    .start_file(&name, stored)
                    .map_err(damaged(dest))
                    .and_then(|()| zip.write_all(&bytes).map_err(io(dest)))
                {
                    failure = Some(e);
                    return Ok(EntryDecision::Stop);
                }
                result.pages += 1;
            }
            Kind::Page => {
                result.skipped.push(Skipped {
                    name,
                    reason: SkipReason::Duplicate,
                });
            }
            Kind::ComicInfo if !result.comic_info && name.matches('/').count() <= 1 => {
                let mut bytes = Vec::new();
                data.take(MAX_COMIC_INFO_BYTES).read_to_end(&mut bytes)?;
                if let Err(e) = zip
                    .start_file("ComicInfo.xml", SimpleFileOptions::default())
                    .map_err(damaged(dest))
                    .and_then(|()| zip.write_all(&bytes).map_err(io(dest)))
                {
                    failure = Some(e);
                    return Ok(EntryDecision::Stop);
                }
                result.comic_info = true;
            }
            Kind::ComicInfo => {}
            Kind::Skip(reason) => {
                result.skipped.push(Skipped { name, reason });
            }
        }
        Ok(EntryDecision::Continue)
    });

    if let Some(err) = failure {
        return Err(err);
    }
    read_result.map_err(|e| sevenz_error(src, &e))?;

    if result.pages == 0 {
        return Err(Error::NoPages(src.to_path_buf()));
    }
    zip.finish()
        .map_err(damaged(dest))?
        .flush()
        .map_err(io(dest))?;
    tmp.as_file().sync_all().map_err(io(dest))?;
    tmp.persist(dest).map_err(|e| Error::Io {
        path: dest.to_path_buf(),
        source: e.error,
    })?;
    Ok(result)
}

fn is_regular_file(entry: &ArchiveEntry) -> bool {
    if entry.is_directory() || entry.is_anti_item() {
        return false;
    }
    if entry.has_windows_attributes {
        // Windows reparse point (symlink or junction).
        if entry.windows_attributes & 0x0400 != 0 {
            return false;
        }
        // POSIX file type stored in the upper 16 bits when bit 15 is set.
        if entry.windows_attributes & 0x8000 != 0 {
            let file_type = (entry.windows_attributes >> 16) & 0o170_000;
            if !matches!(file_type, 0 | 0o100_000) {
                return false;
            }
        }
    }
    true
}

fn sevenz_error(path: &Path, e: &sevenz_rust2::Error) -> Error {
    match e {
        sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => {
            Error::Encrypted(path.to_path_buf())
        }
        sevenz_rust2::Error::BadSignature(_) => Error::NotAnArchive(path.to_path_buf()),
        sevenz_rust2::Error::MaxMemLimited { max_kb, actaul_kb } => Error::Damaged {
            path: path.to_path_buf(),
            message: format!(
                "archive needs {actaul_kb} KiB of decoder memory (limit is {max_kb} KiB)"
            ),
        },
        other => Error::Damaged {
            path: path.to_path_buf(),
            message: other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_are_left_out_count_towards_the_unpacked_limit() {
        let src =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/comics/sample.cb7");
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.cbz");
        // The three pages are 211 bytes and everything is 349.
        let error = sevenz_to_cbz(&src, &dest, 300).unwrap_err();
        assert!(error.to_string().contains("unpack to more"), "{error}");
        assert!(!dest.exists());
        assert_eq!(sevenz_to_cbz(&src, &dest, 349).unwrap().pages, 3);
    }
}
