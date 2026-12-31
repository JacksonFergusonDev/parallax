//! Stream book bundles through the pure-Rust ZIP and 7z readers.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use parallax_comic::Format;
use sevenz_rust2::{ArchiveEntry, ArchiveReader, EntryDecision, Password};

const MAX_ENTRIES: usize = 10_000;
const MAX_BOOK_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_BUNDLE_BYTES: u64 = 8 * MAX_BOOK_BYTES;
/// The most a 7z file may unpack to in all. Files that aren't books still have
/// to be unpacked to get past them.
const MAX_UNPACKED_BYTES: u64 = 32 * MAX_BOOK_BYTES;
/// Cap each 7z header and decoder dictionary at 256 MiB.
const MAX_DECODER_MEMORY_KB: usize = 256 * 1024;

pub fn is_book_archive(path: &Path) -> bool {
    matches!(extension(path).as_str(), "zip" | "rar" | "7z")
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn book_name(name: &str) -> Option<&str> {
    let parts = || name.split(['/', '\\']);
    if name.starts_with(['/', '\\'])
        || name.contains(':')
        || name.chars().any(char::is_control)
        || parts().any(|part| {
            (part.starts_with('.') && part != ".") || part.eq_ignore_ascii_case("__MACOSX")
        })
    {
        return None;
    }
    let base = parts().next_back()?;
    let ext = extension(Path::new(base));
    (base.len() <= 255
        && (matches!(ext.as_str(), "epub" | "kepub" | "cbz" | "cbr" | "cb7")
            || parallax_convert::amazon::EXTENSIONS.contains(&ext.as_str())))
    .then_some(base)
}

pub(super) fn visit(
    path: &Path,
    on_book: &mut impl FnMut(&str),
    import: impl FnMut(&str, &Path),
) -> io::Result<()> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("Choose a ZIP or 7z file."));
    }
    let mut source = BufReader::new(File::open(path)?);
    let Some(format) = Format::from_header(source.fill_buf()?) else {
        return Err(io::Error::other("This file isn't a ZIP or 7z archive."));
    };
    let mut staging = Staging {
        on_book,
        import,
        books: 0,
        bytes: 0,
    };
    match format {
        Format::Zip => visit_zip(source, &mut staging),
        Format::SevenZip => visit_7z(source, &mut staging, MAX_UNPACKED_BYTES),
        Format::Rar => Err(io::Error::other(
            "RAR archives aren't supported. Extract the archive and import the folder or files instead.",
        )),
    }?;
    if staging.books == 0 {
        return Err(io::Error::other(
            "The archive contains no supported book files.",
        ));
    }
    Ok(())
}

fn visit_zip(
    source: BufReader<File>,
    staging: &mut Staging<impl FnMut(&str), impl FnMut(&str, &Path)>,
) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(source).map_err(io::Error::other)?;
    check_entry_count(zip.len())?;
    for i in 0..zip.len() {
        let entry = zip.by_index_data(i).map_err(io::Error::other)?;
        // Some ZIP writers store permissions without a Unix file type.
        if !entry.is_file() || !matches!(entry.unix_mode().unwrap_or(0) & 0o170_000, 0 | 0o100_000)
        {
            continue;
        }
        let name = entry.name().map_err(io::Error::other)?.into_owned();
        if let Some(base) = book_name(&name) {
            staging.book(&name, base, entry.size(), |out, limit| {
                let mut entry = zip.by_index(i).map_err(io::Error::other)?;
                let bytes = io::copy(&mut entry.by_ref().take(limit), out)?;
                // At the limit, check for EOF to verify the CRC and size.
                let extra = if bytes == limit {
                    entry.read(&mut [0])? as u64
                } else {
                    0
                };
                Ok(bytes + extra)
            })?;
        }
    }
    Ok(())
}

fn visit_7z(
    source: BufReader<File>,
    staging: &mut Staging<impl FnMut(&str), impl FnMut(&str, &Path)>,
    most_unpacked: u64,
) -> io::Result<()> {
    let mut reader =
        ArchiveReader::new_with_memory_limit(source, Password::empty(), MAX_DECODER_MEMORY_KB)
            .map_err(sevenz_io_error)?;
    reader.set_thread_count(1);
    check_entry_count(reader.archive().files.len())?;
    // Checked before anything is unpacked. The reader unpacks no more of an
    // entry than its declared size.
    let unpacked = reader
        .archive()
        .files
        .iter()
        .map(ArchiveEntry::size)
        .fold(0, u64::saturating_add);
    if unpacked > most_unpacked {
        return Err(io::Error::other(format!(
            "The files in this archive unpack to more than {} GiB.",
            most_unpacked >> 30
        )));
    }

    let mut failure: Option<io::Error> = None;
    let read_result = reader.for_each_entries_with_decision(|entry, data| {
        if !is_regular_file(entry) {
            return Ok(EntryDecision::Continue);
        }
        let name = entry.name();
        if let Some(base) = book_name(name)
            && let Err(err) = staging.book(name, base, entry.size(), |out, limit| {
                let bytes = io::copy(&mut (&mut *data).take(limit), out)?;
                let extra = if bytes == limit {
                    data.read(&mut [0])? as u64
                } else {
                    0
                };
                Ok(bytes + extra)
            })
        {
            failure = Some(err);
            return Ok(EntryDecision::Stop);
        }
        Ok(EntryDecision::Continue)
    });

    if let Some(err) = failure {
        return Err(err);
    }
    read_result.map_err(sevenz_io_error)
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

fn sevenz_io_error(error: sevenz_rust2::Error) -> io::Error {
    match error {
        sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => {
            io::Error::other("This archive is password-protected.")
        }
        sevenz_rust2::Error::MaxMemLimited { max_kb, actaul_kb } => io::Error::other(format!(
            "This archive needs {actaul_kb} KiB of decoder memory (limit is {max_kb} KiB)."
        )),
        other => io::Error::other(other),
    }
}

struct Staging<'a, Progress, Import> {
    on_book: &'a mut Progress,
    import: Import,
    books: usize,
    bytes: u64,
}

impl<Progress: FnMut(&str), Import: FnMut(&str, &Path)> Staging<'_, Progress, Import> {
    fn book(
        &mut self,
        name: &str,
        base: &str,
        declared_size: u64,
        extract: impl FnOnce(&mut File, u64) -> io::Result<u64>,
    ) -> io::Result<()> {
        check_expansion(
            base,
            declared_size,
            self.bytes.saturating_add(declared_size),
        )?;
        (self.on_book)(base);
        // Keep the basename for metadata fallback, but give each book a new
        // private directory. No archive directory, link or mode is restored.
        let work = tempfile::tempdir()?;
        let staged = work.path().join(base);
        let mut out = File::create_new(&staged)?;
        let limit = MAX_BOOK_BYTES.min(MAX_BUNDLE_BYTES - self.bytes);
        let bytes = extract(&mut out, limit)
            .map_err(|error| io::Error::other(format!("Couldn't extract {name}: {error}")))?;
        check_expansion(base, bytes, self.bytes + bytes)?;
        drop(out);
        (self.import)(name, &staged);
        self.books += 1;
        self.bytes += bytes;
        Ok(())
    }
}

fn check_entry_count(count: usize) -> io::Result<()> {
    if count > MAX_ENTRIES {
        return Err(io::Error::other(
            "The archive has more than 10,000 entries.",
        ));
    }
    Ok(())
}

fn check_expansion(name: &str, book_bytes: u64, total_bytes: u64) -> io::Result<()> {
    if book_bytes > MAX_BOOK_BYTES {
        return Err(io::Error::other(format!("{name} expands beyond 1 GiB.")));
    }
    if total_bytes > MAX_BUNDLE_BYTES {
        return Err(io::Error::other(
            "The books in this archive expand beyond 8 GiB.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_are_not_books_count_towards_the_unpacked_limit() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/book-archives/books.7z");
        let visit = |limit| {
            let source = BufReader::new(File::open(&path).unwrap());
            let mut staging = Staging {
                on_book: &mut |_: &str| {},
                import: |_: &str, _: &Path| {},
                books: 0,
                bytes: 0,
            };
            visit_7z(source, &mut staging, limit).map(|()| staging.books)
        };
        // The two books are 3,814 bytes and the notes beside them 10.
        let error = visit(3820).unwrap_err().to_string();
        assert!(error.contains("unpack to more"), "{error}");
        assert_eq!(visit(3824).unwrap(), 2);
    }
}
