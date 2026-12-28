//! Mutated dictionary queries and binary index inputs must never panic, hang
//! or allocate unbounded memory. See `engineering/fuzzing.md`.

use parallax_dictionary::{fuzz_decode_raw, lookup};
use parallax_testkit::{Limits, fuzz_targets, mutate_bytes, mutate_text, run};

fn raw_index_seed() -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"PDIC");
    buf.push(1); // version
    buf.extend_from_slice(&16u16.to_le_bytes()); // chunk_synsets
    buf.push(1); // shard_count
    for c in [2u32, 1, 0, 0] {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    buf.extend_from_slice(&1u16.to_le_bytes()); // chunk_count
    buf.push(0); // shard
    buf.extend_from_slice(&0u32.to_le_bytes()); // offset
    buf.extend_from_slice(&0u32.to_le_bytes()); // len
    let lemmas = b"cat\ndog\nrun";
    let senses: &[u8] = &[1, 0, 1, 1, 1, 2];
    let exc = b"ran\t1\trun\n";
    buf.extend_from_slice(&(u32::try_from(lemmas.len()).unwrap()).to_le_bytes());
    buf.extend_from_slice(&(u32::try_from(senses.len()).unwrap()).to_le_bytes());
    buf.extend_from_slice(&(u32::try_from(exc.len()).unwrap()).to_le_bytes());
    buf.extend_from_slice(lemmas);
    buf.extend_from_slice(senses);
    buf.extend_from_slice(exc);
    buf
}

fn dictionary_queries(limits: Limits) {
    let seed = "well-known mothers-in-law running".as_bytes().to_vec();
    let text = String::from_utf8(seed.clone()).expect("UTF-8");
    run(
        "dictionary-query",
        limits,
        &[seed],
        |rng| mutate_text(rng, &text).into_bytes(),
        |input| {
            let query = String::from_utf8_lossy(input);
            let _ = lookup(&query);
        },
    );
}

fn dictionary_index(limits: Limits) {
    let seed = raw_index_seed();
    run(
        "dictionary-index",
        limits,
        std::slice::from_ref(&seed),
        |rng| mutate_bytes(rng, &seed, &[]),
        fuzz_decode_raw,
    );
}

fuzz_targets! {
    queries: 1000 => dictionary_queries;
    index: 1000 => dictionary_index;
}
