//! ZIP containers (EPUB, CBZ and book bundles): changes to what's inside, and
//! to the sizes and offsets the archive claims.

use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{Rng, mutate_bytes, mutate_xml};

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

impl Entry {
    pub fn new(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
        }
    }
}

/// The entries of a valid archive.
pub fn read_zip(bytes: &[u8]) -> Vec<Entry> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).expect("a valid seed archive");
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).expect("a valid seed entry");
            let name = file.name().expect("a readable name").into_owned();
            let mut data = Vec::new();
            file.read_to_end(&mut data).expect("a readable entry");
            Entry { name, data }
        })
        .collect()
}

/// A ZIP holding `entries`, in order. Entries the writer refuses (such as a
/// repeated name) are left out.
pub fn build_zip(entries: &[Entry]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for entry in entries {
        let method = if entry.name == "mimetype" {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        if zip.start_file(entry.name.as_str(), options).is_ok() {
            zip.write_all(&entry.data).expect("writing to memory");
        }
    }
    zip.finish().expect("writing to memory").into_inner()
}

const HOSTILE_NAMES: [&str; 12] = [
    "../escape.xhtml",
    "../../../../escape.jpg",
    "/etc/passwd",
    "C:\\escape.epub",
    "..\\escape.cbz",
    "a/../../b.png",
    "nul",
    "",
    "/",
    ".",
    "ComicInfo.xml",
    "META-INF/container.xml",
];

fn is_xml(name: &str) -> bool {
    [".xml", ".opf", ".ncx", ".xhtml", ".html", ".htm", ".smil"]
        .iter()
        .any(|ext| name.to_ascii_lowercase().ends_with(ext))
}

/// Changes what an archive holds, the archive itself, or both.
pub fn mutate_zip(rng: &mut Rng, entries: &[Entry]) -> Vec<u8> {
    let mut entries = entries.to_vec();
    if entries.is_empty() {
        return build_zip(&entries);
    }
    match rng.below(10) {
        0..=4 => {
            for _ in 0..=rng.below(3) {
                let i = rng.below(entries.len());
                let entry = &mut entries[i];
                entry.data = match std::str::from_utf8(&entry.data) {
                    Ok(text) if is_xml(&entry.name) => mutate_xml(rng, text).into_bytes(),
                    _ => mutate_bytes(rng, &entry.data, &[]),
                };
            }
        }
        5 => {
            let i = rng.below(entries.len());
            match rng.below(4) {
                0 => {
                    entries.remove(i);
                }
                1 => {
                    let mut copy = entries[i].clone();
                    copy.name = format!("{}/{}", rng.below(9), copy.name);
                    entries.push(copy);
                }
                2 => (*rng.pick(&HOSTILE_NAMES)).clone_into(&mut entries[i].name),
                _ => {
                    let long = "a".repeat(*rng.pick(&[300, 5_000, 60_000]));
                    entries[i].name = format!("{long}/{}", entries[i].name);
                }
            }
        }
        6 => return lie_about_sizes(rng, &build_zip(&entries)),
        _ => return mutate_bytes(rng, &build_zip(&entries), &[]),
    }
    build_zip(&entries)
}

/// Offsets and widths of the fields that describe sizes.
type Fields = &'static [(usize, usize)];

/// Rewrites a size, offset or count in a ZIP's headers.
pub fn lie_about_sizes(rng: &mut Rng, zip: &[u8]) -> Vec<u8> {
    const FIELDS: [(&[u8], Fields); 3] = [
        (
            b"PK\x01\x02",
            &[(20, 4), (24, 4), (28, 2), (30, 2), (42, 4)],
        ),
        (b"PK\x03\x04", &[(18, 4), (22, 4), (26, 2), (28, 2)]),
        (b"PK\x05\x06", &[(8, 2), (10, 2), (12, 4), (16, 4)]),
    ];
    let mut out = zip.to_vec();
    for _ in 0..=rng.below(3) {
        let (signature, fields) = rng.pick(&FIELDS);
        let found: Vec<usize> = zip
            .windows(4)
            .enumerate()
            .filter_map(|(i, w)| (w == *signature).then_some(i))
            .collect();
        if found.is_empty() {
            continue;
        }
        let header = *rng.pick(&found);
        let &(offset, width) = rng.pick(fields);
        let Some(field) = out.get_mut(header + offset..header + offset + width) else {
            continue;
        };
        let mut current = [0u8; 8];
        current[..width].copy_from_slice(field);
        let current = u64::from_le_bytes(current);
        let value = match rng.below(7) {
            0 => 0,
            1 => u64::MAX,
            2 => u64::MAX - 1,
            3 => current.wrapping_add(1),
            4 => current.wrapping_sub(1),
            5 => 0x7FFF_FFF0,
            _ => rng.next_u64(),
        };
        field.copy_from_slice(&value.to_le_bytes()[..width]);
    }
    out
}
