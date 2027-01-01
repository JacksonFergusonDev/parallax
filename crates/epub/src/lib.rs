//! Reading and editing EPUB metadata.
//!
//! Edits are splices into the original OPF text: only the elements this crate
//! manages (title, creators, subjects, series) are removed and re-added, so
//! everything else in the package document survives byte for byte. Every
//! other zip entry is copied without recompression.

mod extent;
mod inspect;
mod kepub;
mod opf;
pub mod positions;
mod reading;
mod repair;
mod text;
mod xml;

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub use extent::{Extent, SectionExtent};
pub use inspect::{Inspection, inspect, is_clutter};
pub use kepub::{StripReport, has_drm, strip_kobo_markup};
pub use opf::{Contributor, Identifier};
pub use reading::{BookFile, Entry};
pub use repair::{RepairCounts, Repairs, repairs};
pub use text::{TextSection, each_section, section_text, text};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not a valid EPUB: {0}")]
    Invalid(String),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The largest entry read whole. A damaged or hostile archive can expand
/// without end.
const MAX_ENTRY: u64 = 64 << 20;

/// Metadata this app reads. Only the fields in [`MetadataEdit`] are written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    /// Translators, illustrators, editors… (not the book producer).
    pub contributors: Vec<Contributor>,
    pub series: Option<String>,
    /// Kept as text: "1", "2.5".
    pub series_index: Option<String>,
    pub tags: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    /// ISO 8601, to whatever precision the EPUB gives: "1997", "2013-05-15T04:00:00+00:00".
    pub published: Option<String>,
    pub description: Option<String>,
    pub identifiers: Vec<Identifier>,
}

/// The editable subset of [`Metadata`]. Writing replaces all of these fields,
/// except `contributors`, which is left as it is when `None`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct MetadataEdit {
    pub title: String,
    pub authors: Vec<String>,
    /// `None` leaves the book's contributors as they are.
    #[serde(default)]
    pub contributors: Option<Vec<Contributor>>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Cover {
    pub data: Vec<u8>,
    pub media_type: String,
}

/// An EPUB on disk with its package document loaded.
pub struct Epub {
    path: PathBuf,
    opf_path: String,
    opf: String,
    /// Applied to copies written; see [`Epub::repaired`].
    repairs: Repairs,
}

impl Epub {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let mut zip = open_zip(&path)?;
        let container = read_entry(&mut zip, "META-INF/container.xml")?;
        let opf_path = opf::rootfile_path(&container)?;
        let opf = read_entry(&mut zip, &opf_path)?;
        // Fail early on unparsable package documents.
        xml::parse_package(&opf).map_err(|e| Error::Invalid(format!("{opf_path}: {e}")))?;
        Ok(Self {
            path,
            opf_path,
            opf,
            repairs: Repairs::default(),
        })
    }

    /// Puts broken links and cover pages right in the copies written from now
    /// on. The file itself isn't changed.
    pub fn repaired(mut self) -> Result<Self> {
        self.repairs = repairs(&self.path)?;
        Ok(self)
    }

    pub fn metadata(&self) -> Metadata {
        opf::read_metadata(&self.doc())
    }

    /// The cover image declared in the manifest, if any.
    pub fn cover(&self) -> Result<Option<Cover>> {
        let Some((href, media_type)) = opf::cover_item(&self.doc()) else {
            return Ok(None);
        };
        let entry = resolve_href(&self.opf_path, &href);
        let mut zip = open_zip(&self.path)?;
        let Ok(data) = read_entry_bytes(&mut zip, &entry) else {
            return Ok(None);
        };
        Ok(Some(Cover { data, media_type }))
    }

    /// Media type of the existing cover image, so a replacement can be encoded
    /// to match and swapped in place.
    pub fn cover_media_type(&self) -> Option<String> {
        opf::cover_item(&self.doc()).map(|(_, media_type)| media_type)
    }

    /// Writes a copy of this EPUB to `out` with `edit` applied.
    pub fn write_with_metadata(&self, edit: &MetadataEdit, out: &Path) -> Result<()> {
        self.write(edit, None, out)
    }

    /// Writes a copy of this EPUB to `out` with `edit` applied and, if given,
    /// `cover` as the cover image. A cover with the same media type as the
    /// existing one replaces its bytes, so pages that show it (title pages)
    /// update too; otherwise a new manifest item is added and declared as the
    /// cover in both EPUB2 and EPUB3 style.
    pub fn write(&self, edit: &MetadataEdit, cover: Option<&Cover>, out: &Path) -> Result<()> {
        let mut new_opf = opf::apply_edit(&self.opf, edit)?;
        let existing = opf::cover_item(&self.doc());
        // (zip entry name, bytes) of the cover to write.
        let mut cover_entry: Option<(String, &[u8])> = None;
        if let Some(cover) = cover {
            match existing {
                Some((href, media_type)) if media_type == cover.media_type => {
                    cover_entry = Some((resolve_href(&self.opf_path, &href), &cover.data));
                }
                _ => {
                    let ext = match cover.media_type.as_str() {
                        "image/png" => "png",
                        "image/gif" => "gif",
                        "image/webp" => "webp",
                        _ => "jpg",
                    };
                    let href = format!("parallax-cover.{ext}");
                    new_opf = opf::add_cover_item(&new_opf, &href, &cover.media_type)?;
                    cover_entry = Some((resolve_href(&self.opf_path, &href), &cover.data));
                }
            }
        }

        let manifest_names: HashSet<String> = self
            .doc()
            .descendants()
            .filter(|n| n.tag_name().name() == "item")
            .filter_map(|n| n.attribute("href"))
            .map(|href| resolve_href(&self.opf_path, href))
            .collect();
        let mut src = open_zip(&self.path)?;
        let file = File::create(out).map_err(|e| io_err(out, e))?;
        let mut dst = ZipWriter::new(BufWriter::new(file));
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        // The OCF spec requires `mimetype` first and stored uncompressed.
        dst.start_file(
            "mimetype",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        dst.write_all(b"application/epub+zip")
            .map_err(|e| io_err(out, e))?;

        for i in 0..src.len() {
            let entry = src.by_index_raw(i)?;
            let name = entry.name()?.into_owned();
            // Operating-system clutter isn't part of the book; it's left out of
            // every copy written (the stored original keeps it).
            if name == "mimetype"
                || cover_entry.as_ref().is_some_and(|(n, _)| *n == name)
                || is_clutter(&name) && !manifest_names.contains(&name)
            {
                continue;
            }
            if name == self.opf_path {
                drop(entry);
                dst.start_file(name, deflated)?;
                dst.write_all(new_opf.as_bytes())
                    .map_err(|e| io_err(out, e))?;
            } else if let Some(text) = self.repairs.documents.get(&name) {
                drop(entry);
                dst.start_file(name, deflated)?;
                dst.write_all(text.as_bytes()).map_err(|e| io_err(out, e))?;
            } else {
                dst.raw_copy_file(entry)?;
            }
        }
        if let Some((name, data)) = cover_entry {
            // Images are already compressed.
            dst.start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )?;
            dst.write_all(data).map_err(|e| io_err(out, e))?;
        }
        dst.finish()?.flush().map_err(|e| io_err(out, e))?;
        Ok(())
    }

    fn doc(&self) -> roxmltree::Document<'_> {
        xml::parse_package(&self.opf).expect("validated in open()")
    }
}

fn open_zip(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
    let file = File::open(path).map_err(|e| io_err(path, e))?;
    ZipArchive::new(BufReader::new(file))
        .map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))
}

fn read_entry_bytes(zip: &mut ZipArchive<BufReader<File>>, name: &str) -> Result<Vec<u8>> {
    let mut entry = zip
        .by_name(name)
        .map_err(|_| Error::Invalid(format!("missing {name}")))?;
    read_limited(&mut entry, name)
}

fn read_limited(
    entry: &mut zip::read::ZipFile<'_, BufReader<File>>,
    name: &str,
) -> Result<Vec<u8>> {
    // The declared size is only a hint, and may be a lie.
    let size = entry.size().min(MAX_ENTRY);
    let mut buf = Vec::with_capacity(usize::try_from(size.min(1 << 20)).unwrap_or(0));
    entry
        .take(MAX_ENTRY + 1)
        .read_to_end(&mut buf)
        .map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
    if buf.len() as u64 > MAX_ENTRY {
        return Err(Error::Invalid(format!("{name} is too large to read")));
    }
    Ok(buf)
}

fn read_entry(zip: &mut ZipArchive<BufReader<File>>, name: &str) -> Result<String> {
    let bytes = read_entry_bytes(zip, name)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// Resolves a manifest href (relative to the OPF, possibly percent-encoded)
/// to a zip entry name.
fn resolve_href(opf_path: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(href));
    let mut parts: Vec<&str> = opf_path
        .rsplit_once('/')
        .map_or(vec![], |(dir, _)| dir.split('/').collect());
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn io_err(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_hrefs() {
        assert_eq!(
            resolve_href("OEBPS/content.opf", "images/c%20v.jpg"),
            "OEBPS/images/c v.jpg"
        );
        assert_eq!(
            resolve_href("OEBPS/content.opf", "../cover.jpg"),
            "cover.jpg"
        );
        assert_eq!(resolve_href("content.opf", "cover.jpg#x"), "cover.jpg");
    }
}
