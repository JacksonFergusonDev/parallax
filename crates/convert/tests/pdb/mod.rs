//! Taking MOBI and AZW3 files apart and putting them back together.

/// The records of a PDB file (MOBI and AZW3).
pub fn records(book: &[u8]) -> Vec<Vec<u8>> {
    let count = usize::from(u16::from_be_bytes([book[76], book[77]]));
    let offset = |i: usize| {
        let at = 78 + i * 8;
        u32::from_be_bytes(book[at..at + 4].try_into().expect("four bytes")) as usize
    };
    (0..count)
        .map(|i| {
            let end = if i + 1 < count {
                offset(i + 1)
            } else {
                book.len()
            };
            book[offset(i)..end].to_vec()
        })
        .collect()
}

/// `book` with `records` in place of its own, and the record list to match.
pub fn with_records(book: &[u8], records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = book[..78].to_vec();
    out[76..78].copy_from_slice(&u16::try_from(records.len()).expect("few").to_be_bytes());
    let mut at = 78 + records.len() * 8 + 2;
    for (i, record) in records.iter().enumerate() {
        out.extend_from_slice(&u32::try_from(at).expect("small").to_be_bytes());
        out.extend_from_slice(&u32::try_from(i * 2).expect("few").to_be_bytes());
        at += record.len();
    }
    out.extend_from_slice(&[0, 0]);
    for record in records {
        out.extend_from_slice(record);
    }
    out
}
