//! Reading a book's files one at a time, for a reader to display.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use serde::Serialize;
use zip::ZipArchive;

use crate::{Error, Repairs, Result, SectionExtent, extent, opf, repairs, xml};

/// The most one file in a book may unpack to, so a zip bomb can't exhaust
/// memory. Real entries are far smaller: the largest in a 95 MB book is 12 MB.
const MAX_ENTRY: u64 = 256 * 1024 * 1024;

/// A file inside a book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Entry {
    pub name: String,
    pub size: u64,
}

/// An open book, which stays open so each file is a seek rather than a reread
/// of the central directory.
pub struct BookFile {
    path: PathBuf,
    zip: ZipArchive<BufReader<File>>,
    repairs: Repairs,
}

impl BookFile {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        Ok(Self {
            path: path.to_owned(),
            zip: ZipArchive::new(BufReader::new(file))?,
            repairs: Repairs::default(),
        })
    }

    /// Like [`BookFile::open`], with broken links and cover pages put right
    /// as they're read. A book that can't be repaired reads as it is.
    pub fn open_repaired(path: &Path) -> Result<Self> {
        Ok(Self {
            repairs: repairs(path).unwrap_or_default(),
            ..Self::open(path)?
        })
    }

    /// Every file in the book, leaving out folders.
    pub fn entries(&mut self) -> Result<Vec<Entry>> {
        let mut entries = Vec::with_capacity(self.zip.len());
        for i in 0..self.zip.len() {
            let entry = self.zip.by_index(i)?;
            if !entry.is_dir() {
                let name = entry.name()?.into_owned();
                let size = self
                    .repairs
                    .documents
                    .get(&name)
                    .map_or(entry.size(), |text| text.len() as u64);
                entries.push(Entry { name, size });
            }
        }
        Ok(entries)
    }

    /// The contents of the file called `name`. Names only ever look inside the
    /// zip, so a book can't use one to reach the file system.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        if let Some(text) = self.repairs.documents.get(name) {
            return Ok(text.clone().into_bytes());
        }
        let entry = self.zip.by_name(name)?;
        let mut data = Vec::new();
        entry
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut data)
            .map_err(|source| Error::Io {
                path: self.path.clone(),
                source,
            })?;
        if data.len() as u64 > MAX_ENTRY {
            return Err(Error::Invalid(format!("{name} is too large to read")));
        }
        Ok(data)
    }

    /// Measures each spine document directly from this already-opened archive,
    /// respecting repaired documents without reopening the file.
    pub fn section_extents(&mut self) -> Result<Vec<SectionExtent>> {
        let container_bytes = self.read("META-INF/container.xml")?;
        let container = String::from_utf8_lossy(&container_bytes);
        let opf_path = opf::rootfile_path(&container)?;
        let opf_bytes = self.read(&opf_path)?;
        let opf_text = String::from_utf8_lossy(&opf_bytes)
            .trim_start_matches('\u{feff}')
            .to_owned();
        let doc = xml::parse_package(&opf_text)
            .map_err(|e| Error::Invalid(format!("{opf_path}: {e}")))?;
        let (sections, _) = extent::measure_from_opf(&opf_path, &doc, false, |entry_name| {
            let bytes = self.read(entry_name).ok()?;
            Some(
                String::from_utf8_lossy(&bytes)
                    .trim_start_matches('\u{feff}')
                    .to_owned(),
            )
        });
        Ok(sections)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn book(dir: &Path) -> PathBuf {
        let path = dir.join("book.epub");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        zip.add_directory("OEBPS/", options).unwrap();
        zip.start_file("OEBPS/one.xhtml", options).unwrap();
        zip.write_all(b"<html/>").unwrap();
        zip.finish().unwrap();
        path
    }

    #[test]
    fn lists_files_and_reads_them_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = BookFile::open(&book(dir.path())).unwrap();
        assert_eq!(
            book.entries().unwrap(),
            [Entry {
                name: "OEBPS/one.xhtml".to_owned(),
                size: 7,
            }]
        );
        assert_eq!(book.read("OEBPS/one.xhtml").unwrap(), b"<html/>");
    }

    #[test]
    fn names_never_leave_the_zip() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("secret.txt"), "secret").unwrap();
        let mut book = BookFile::open(&book(dir.path())).unwrap();
        assert!(book.read("../secret.txt").is_err());
        assert!(book.read("/etc/hosts").is_err());
    }
}
