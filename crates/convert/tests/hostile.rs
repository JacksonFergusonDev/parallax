//! Amazon books that once crashed the converter, hung it or made it run out
//! of memory. Each is a good fixture with a few bytes changed.

mod pdb;

use std::time::Duration;

use parallax_convert::Converter;
use parallax_convert::amazon::{EpubToAzw3, InProcess};
use parallax_testkit::{Limits, build_zip, fixture, read_zip, run};
use pdb::{records, with_records};

/// Converts `book`, which may succeed or give an error, and fails the test if
/// it panics, hangs or uses far more memory than a small book needs.
fn survives(name: &str, book: Vec<u8>) {
    let limits = Limits {
        iterations: 0,
        seed: 0,
        timeout: Duration::from_secs(20),
        memory: 512 << 20,
    };
    let dir = tempfile::tempdir().unwrap();
    run(
        name,
        limits,
        &[book],
        |_| unreachable!("no iterations"),
        move |input| {
            let path = dir.path().join("in.mobi");
            std::fs::write(&path, input).unwrap();
            let _ = InProcess.convert(&path, &dir.path().join("out.epub"));
        },
    );
}

/// `file` with one byte of one record changed.
fn with_byte(file: &str, record: usize, at: usize, byte: u8) -> Vec<u8> {
    let book = fixture(file);
    let mut all = records(&book);
    all[record][at] = byte;
    with_records(&book, &all)
}

fn put(record: &mut [u8], at: usize, value: u32) {
    record[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

#[test]
fn text_shorter_than_its_index_says() {
    // Compressed text read as if it weren't, so it ends early.
    survives("azw3-short-text", with_byte("amazon/book.azw3", 0, 1, 1));
}

#[test]
fn a_skeleton_outside_the_text() {
    survives("azw3-skeleton", with_byte("amazon/book.azw3", 9, 260, 132));
}

/// The old MOBI with compression set to HUFF/CDIC and these records added.
fn huffman(added: &[Vec<u8>], count: u32) -> Vec<u8> {
    let book = fixture("amazon/old.mobi");
    let mut all = records(&book);
    let first = u32::try_from(all.len()).unwrap();
    all[0][..2].copy_from_slice(b"DH");
    put(&mut all[0], 0x70, first);
    put(&mut all[0], 0x74, count);
    all.extend_from_slice(added);
    with_records(&book, &all)
}

fn huff_table() -> Vec<u8> {
    let mut huff = b"HUFF\0\0\0\x18".to_vec();
    huff.extend_from_slice(&24u32.to_be_bytes());
    huff.extend_from_slice(&(24 + 1024u32).to_be_bytes());
    huff.resize(24, 0);
    // Every byte is a whole code of eight bits.
    for _ in 0..256 {
        huff.extend_from_slice(&0x0000_FF88u32.to_be_bytes());
    }
    huff.resize(24 + 1024 + 256, 0);
    huff
}

#[test]
fn billions_of_dictionary_records() {
    survives("mobi-huff-count", huffman(&[huff_table()], u32::MAX));
}

#[test]
fn a_dictionary_of_one_long_phrase_repeated() {
    let phrases = 30_000u16;
    let mut cdic = b"CDIC\0\0\0\x10".to_vec();
    cdic.extend_from_slice(&u32::from(phrases).to_be_bytes());
    cdic.extend_from_slice(&16u32.to_be_bytes());
    for _ in 0..phrases {
        cdic.extend_from_slice(&(phrases * 2).to_be_bytes());
    }
    cdic.extend_from_slice(&0xFFFFu16.to_be_bytes());
    cdic.resize(cdic.len() + 0x7FFF, b'a');
    survives("mobi-huff-dictionary", huffman(&[huff_table(), cdic], 2));
}

#[test]
fn record_offsets_that_go_back_and_forth() {
    // Two thousand dictionary records, every other one the same megabyte.
    let pairs = 1000;
    let mut all = vec![Vec::new(); 2 * pairs];
    all.push(vec![b'x'; 1 << 20]);
    let mut book = huffman(&[vec![huff_table()], all].concat(), 2001);
    let count = usize::from(u16::from_be_bytes([book[76], book[77]]));
    let end = u32::try_from(book.len()).unwrap();
    let start = end - (1 << 20);
    for i in count - 2 * pairs - 1..count {
        let at = 78 + i * 8;
        put(&mut book, at, if i % 2 == 0 { start } else { end });
    }
    survives("mobi-record-offsets", book);
}

#[test]
fn phrases_that_each_expand_to_far_more_than_they_hold() {
    let nodes = 100u8;
    // Phrase 0 is 32 KB of text; each of the others is that, 300 times over.
    let mut offsets = Vec::new();
    let mut phrases = Vec::new();
    let base = 2 * (u16::from(nodes) + 1);
    let mut add = |flags: u16, body: &[u8]| {
        offsets.push(base + u16::try_from(phrases.len()).unwrap());
        let length = u16::try_from(body.len()).unwrap();
        phrases.extend_from_slice(&(flags | length).to_be_bytes());
        phrases.extend_from_slice(body);
    };
    add(0x8000, &vec![b'a'; 0x7FFF]);
    for _ in 0..nodes {
        // The byte 255 stands for phrase 0.
        add(0, &[0xFF; 300]);
    }
    let mut cdic = b"CDIC\0\0\0\x10".to_vec();
    cdic.extend_from_slice(&(u32::from(nodes) + 1).to_be_bytes());
    cdic.extend_from_slice(&16u32.to_be_bytes());
    for offset in offsets {
        cdic.extend_from_slice(&offset.to_be_bytes());
    }
    cdic.extend_from_slice(&phrases);

    // One text record for each of the others, then the dictionary.
    let book = fixture("amazon/old.mobi");
    let mut header = records(&book).swap_remove(0);
    header[..2].copy_from_slice(b"DH");
    header[8..10].copy_from_slice(&u16::from(nodes).to_be_bytes());
    put(&mut header, 0x70, u32::from(nodes) + 1);
    put(&mut header, 0x74, 2);
    header[0xF2..0xF4].fill(0);
    let mut all = vec![header];
    all.extend((1..=nodes).map(|node| vec![255 - node]));
    all.push(huff_table());
    all.push(cdic);
    // A large last record raises the limit on the book's whole text.
    all.push(vec![0; 16 << 20]);
    survives("mobi-huff-nodes", with_records(&book, &all));
}

/// An INDX record of `entries`, or the header of an index with that many
/// records after it.
fn indx(entries: &[Vec<u8>], records_after: Option<u32>) -> Vec<u8> {
    let mut record = vec![0; 192];
    record[..4].copy_from_slice(b"INDX");
    if let Some(count) = records_after {
        put(&mut record, 24, count);
        put(&mut record, 180, 192);
        // One tag, 21, an entry's parent; then the end of the control byte.
        record.extend_from_slice(b"TAGX");
        record.extend_from_slice(&20u32.to_be_bytes());
        record.extend_from_slice(&1u32.to_be_bytes());
        record.extend_from_slice(&[21, 1, 1, 0, 0, 0, 0, 1]);
        return record;
    }
    let mut offsets = Vec::new();
    for entry in entries {
        offsets.push(u16::try_from(record.len()).unwrap());
        record.extend_from_slice(entry);
    }
    let table = u32::try_from(record.len()).unwrap();
    put(&mut record, 20, table);
    put(&mut record, 24, u32::try_from(entries.len()).unwrap());
    record.extend_from_slice(b"IDXT");
    for offset in offsets {
        record.extend_from_slice(&offset.to_be_bytes());
    }
    record
}

#[test]
fn a_contents_list_thousands_of_levels_deep() {
    let book = fixture("amazon/old.mobi");
    let mut all = records(&book);
    let index = u32::try_from(all.len()).unwrap();
    put(&mut all[0], 0xF4, index);
    let entry = |i: u32| {
        // A one-letter name, the control byte, then the parent as a
        // variable-width number ending in a byte with the top bit set.
        let mut entry = vec![1, b'x', u8::from(i > 0)];
        if let Some(parent) = i.checked_sub(1) {
            for shift in [14, 7] {
                entry.push(((parent >> shift) & 0x7F).to_le_bytes()[0]);
            }
            entry.push((parent & 0x7F).to_le_bytes()[0] | 0x80);
        }
        entry
    };
    let entries: Vec<_> = (0..50_000).map(entry).collect();
    let chunks: Vec<_> = entries.chunks(5000).collect();
    all.push(indx(&[], Some(u32::try_from(chunks.len()).unwrap())));
    all.extend(chunks.iter().map(|chunk| indx(chunk, None)));
    survives("mobi-deep-contents", with_records(&book, &all));
}

#[test]
fn a_chapter_listed_thousands_of_times() {
    let mut entries = read_zip(&fixture("reader/long.epub"));
    let opf = entries
        .iter_mut()
        .find(|entry| entry.name == "book.opf")
        .unwrap();
    let repeats = r#"<itemref idref="c0"/>"#.repeat(20_000);
    opf.data = String::from_utf8(opf.data.clone())
        .unwrap()
        .replace("</spine>", &format!("{repeats}</spine>"))
        .into_bytes();

    let dir = tempfile::tempdir().unwrap();
    let (epub, azw3) = (dir.path().join("in.epub"), dir.path().join("out.azw3"));
    std::fs::write(&epub, build_zip(&entries)).unwrap();
    EpubToAzw3.convert(&epub, &azw3).unwrap();
    // The book's six chapters come to under 100 KB.
    assert!(std::fs::metadata(&azw3).unwrap().len() < 1 << 20);
}
