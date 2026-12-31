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

/// An INDX record holding `entries`.
fn indx(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut record = vec![0; 192];
    record[..4].copy_from_slice(b"INDX");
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

/// The first record of an index with `count` records after it, whose entries
/// have these tags: each is a number, values per entry and bits in the
/// control byte.
fn index_header(count: usize, tags: &[[u8; 3]]) -> Vec<u8> {
    let mut record = vec![0; 192];
    record[..4].copy_from_slice(b"INDX");
    put(&mut record, 24, u32::try_from(count).unwrap());
    put(&mut record, 180, 192);
    record.extend_from_slice(b"TAGX");
    record.extend_from_slice(&u32::try_from(16 + 4 * tags.len()).unwrap().to_be_bytes());
    record.extend_from_slice(&1u32.to_be_bytes());
    for &[tag, values, bits] in tags {
        record.extend_from_slice(&[tag, values, bits, 0]);
    }
    record.extend_from_slice(&[0, 0, 0, 1]);
    record
}

/// A variable-width number: seven bits a byte, the top bit marking the last.
fn number(value: u32) -> Vec<u8> {
    let mut bytes = vec![(value & 0x7F).to_le_bytes()[0] | 0x80];
    let mut rest = value >> 7;
    while rest > 0 {
        bytes.insert(0, (rest & 0x7F).to_le_bytes()[0]);
        rest >>= 7;
    }
    bytes
}

/// An index entry: its name, the control byte and the values.
fn entry(name: &str, control: u8, values: &[u32]) -> Vec<u8> {
    let mut entry = vec![u8::try_from(name.len()).unwrap()];
    entry.extend_from_slice(name.as_bytes());
    entry.push(control);
    for &value in values {
        entry.extend(number(value));
    }
    entry
}

/// The old MOBI with its contents index replaced by `index`.
fn with_contents(index: Vec<Vec<u8>>) -> Vec<u8> {
    let book = fixture("amazon/old.mobi");
    let mut all = records(&book);
    let first = u32::try_from(all.len()).unwrap();
    put(&mut all[0], 0xF4, first);
    all.extend(index);
    with_records(&book, &all)
}

#[test]
fn index_records_that_claim_billions_of_entries() {
    let mut index = vec![index_header(200, &[[21, 1, 1]])];
    for _ in 0..200 {
        let mut record = indx(&[]);
        put(&mut record, 24, u32::MAX);
        index.push(record);
    }
    survives("mobi-index-count", with_contents(index));
}

#[test]
fn an_index_that_parses_the_same_bytes_again_and_again() {
    // One long entry of 50,000 values, then a table pointing back and forth
    // between its ends.
    let mut long = entry("x", 3, &[50_000]);
    long.extend(std::iter::repeat_n(0x81, 50_000));
    let mut record = indx(&[long]);
    let end = u16::try_from(192 + 50_006).unwrap();
    record.truncate(usize::from(end));
    let table = u32::from(end);
    put(&mut record, 20, table);
    // Every copy kept would come to 800 MB.
    put(&mut record, 24, 8000);
    record.extend_from_slice(b"IDXT");
    for _ in 0..4000 {
        record.extend_from_slice(&192u16.to_be_bytes());
        record.extend_from_slice(&end.to_be_bytes());
    }
    let index = vec![index_header(1, &[[21, 1, 3]]), record];
    survives("mobi-index-overlap", with_contents(index));
}

/// The AZW3 with `text` as its whole text, stored as it is, and these
/// indexes of files, the pieces that go in them, and the contents.
fn kf8(text: Vec<u8>, skeletons: &[Vec<u8>], pieces: &[Vec<u8>], contents: &[Vec<u8>]) -> Vec<u8> {
    let book = fixture("amazon/book.azw3");
    let mut all = records(&book);
    all[0][..2].copy_from_slice(&1u16.to_be_bytes());
    all[0][8..10].copy_from_slice(&1u16.to_be_bytes());
    all[0][0xF2..0xF4].fill(0);
    put(&mut all[0], 0xC0, u32::MAX);
    all[1] = text;
    for (at, tags, entries) in [
        (0xFC, &[[1, 1, 1], [6, 2, 2]][..], skeletons),
        (0xF8, &[[6, 2, 1]][..], pieces),
        (0xF4, &[[1, 1, 1], [6, 2, 2]][..], contents),
    ] {
        let first = u32::try_from(all.len()).unwrap();
        put(
            &mut all[0],
            at,
            if entries.is_empty() { u32::MAX } else { first },
        );
        if !entries.is_empty() {
            let chunks: Vec<_> = entries.chunks(1000).collect();
            all.push(index_header(chunks.len(), tags));
            all.extend(chunks.into_iter().map(indx));
        }
    }
    with_records(&book, &all)
}

fn long_text() -> Vec<u8> {
    format!(
        "<html><body><p>{}</p></body></html>",
        "word ".repeat(200_000)
    )
    .into_bytes()
}

#[test]
fn a_thousand_files_that_each_claim_the_whole_text() {
    let text = long_text();
    let length = u32::try_from(text.len()).unwrap();
    let files: Vec<_> = (0..1000)
        .map(|i| entry(&format!("S{i}"), 3, &[0, 0, length]))
        .collect();
    survives("azw3-skeletons", kf8(text, &files, &[], &[]));
}

#[test]
fn a_thousand_pieces_that_each_claim_the_whole_text() {
    let text = long_text();
    let length = u32::try_from(text.len()).unwrap();
    // Empty files, so that each piece is taken from the start of the text.
    let files: Vec<_> = (0..1000)
        .map(|i| entry(&format!("S{i}"), 3, &[1, 0, 0]))
        .collect();
    let pieces: Vec<_> = (0..1000).map(|_| entry("0", 1, &[0, length])).collect();
    survives("azw3-pieces", kf8(text, &files, &pieces, &[]));
}

/// Positions near the largest number, which builds that check for overflow
/// (the tests') once stopped at.
#[test]
fn contents_that_point_past_the_largest_position() {
    let text = b"<html><body><p>Text.</p></body></html>".to_vec();
    let files = [entry("S0", 3, &[0, u32::MAX, 10])];
    let pieces = [entry("4294967295", 1, &[0, 0])];
    // By position, and by piece and offset.
    for contents in [entry("a", 1, &[u32::MAX]), entry("b", 2, &[0, 1])] {
        survives(
            "azw3-positions",
            kf8(text.clone(), &files, &pieces, &[contents]),
        );
    }
}

/// Damage to one record's offset, which leaves a book that still converts.
#[test]
fn a_record_offset_that_is_merely_wrong() {
    for (file, record) in [
        ("amazon/book.azw3", 4),
        ("amazon/book.azw3", 12),
        ("amazon/combo.mobi", 3),
        ("amazon/combo.mobi", 22),
        ("amazon/old.mobi", 4),
        ("amazon/old.mobi", 9),
    ] {
        let mut book = fixture(file);
        let next: [u8; 4] = book[78 + 8 * (record + 1)..][..4].try_into().unwrap();
        put(&mut book, 78 + 8 * record, u32::from_be_bytes(next) + 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("in.mobi");
        std::fs::write(&path, &book).unwrap();
        InProcess
            .convert(&path, &dir.path().join("out.epub"))
            .unwrap_or_else(|e| panic!("{file}, record {record}: {e}"));
    }
}

#[test]
fn a_contents_list_thousands_of_levels_deep() {
    // Each entry's parent is the one before it.
    let entries: Vec<_> = (0..50_000u32)
        .map(|i| match i.checked_sub(1) {
            Some(parent) => entry("x", 1, &[parent]),
            None => entry("x", 0, &[]),
        })
        .collect();
    let chunks: Vec<_> = entries.chunks(5000).collect();
    let mut index = vec![index_header(chunks.len(), &[[21, 1, 1]])];
    index.extend(chunks.into_iter().map(indx));
    survives("mobi-deep-contents", with_contents(index));
}

/// The long book with its first chapter listed `extra` more times.
fn repeated(extra: usize) -> Vec<u8> {
    let mut entries = read_zip(&fixture("reader/long.epub"));
    let opf = entries
        .iter_mut()
        .find(|entry| entry.name == "book.opf")
        .unwrap();
    let repeats = r#"<itemref idref="c0"/>"#.repeat(extra);
    opf.data = String::from_utf8(opf.data.clone())
        .unwrap()
        .replace("</spine>", &format!("{repeats}</spine>"))
        .into_bytes();
    build_zip(&entries)
}

#[test]
fn a_chapter_listed_thousands_of_times() {
    let dir = tempfile::tempdir().unwrap();
    let (epub, azw3) = (dir.path().join("in.epub"), dir.path().join("out.azw3"));
    std::fs::write(&epub, repeated(20_000)).unwrap();
    EpubToAzw3.convert(&epub, &azw3).unwrap();
    // All 20,000 would be 260 MB.
    assert!(std::fs::metadata(&azw3).unwrap().len() < 32 << 20);
}

#[test]
fn a_chapter_listed_twice_appears_twice() {
    let dir = tempfile::tempdir().unwrap();
    let (epub, azw3) = (dir.path().join("in.epub"), dir.path().join("out.azw3"));
    std::fs::write(&epub, repeated(1)).unwrap();
    EpubToAzw3.convert(&epub, &azw3).unwrap();
    let back = dir.path().join("back.epub");
    InProcess.convert(&azw3, &back).unwrap();
    let copies: usize = read_zip(&std::fs::read(back).unwrap())
        .iter()
        .map(|entry| {
            String::from_utf8_lossy(&entry.data)
                .matches("Paragraph 1.1.")
                .count()
        })
        .sum();
    assert_eq!(copies, 2);
}

#[test]
fn a_container_file_that_expands_without_end() {
    let mut entries = read_zip(&fixture("epub/minimal.epub"));
    let container = entries
        .iter_mut()
        .find(|entry| entry.name == "META-INF/container.xml")
        .unwrap();
    // Well formed, so only its size is wrong.
    container.data.resize(65 << 20, b' ');
    let dir = tempfile::tempdir().unwrap();
    let (epub, azw3) = (dir.path().join("in.epub"), dir.path().join("out.azw3"));
    std::fs::write(&epub, build_zip(&entries)).unwrap();
    let error = EpubToAzw3.convert(&epub, &azw3).unwrap_err().to_string();
    assert!(error.contains("size limit"), "{error}");
}
