//! Mutated books must make boko give an error or a partial book, never a
//! panic, a hang or runaway memory. See `engineering/fuzzing.md`.

mod pdb;

use std::path::Path;
use std::sync::Arc;

use parallax_convert::Converter;
use parallax_convert::amazon::{EpubToAzw3, InProcess};
use parallax_testkit::{
    Limits, Rng, fixture, fuzz_targets, mutate_bytes, mutate_zip, read_zip, run,
};
use pdb::{records, with_records};

/// Damages one or two records, which reaches further into the reader than
/// damage anywhere in the file.
fn mutate_records(rng: &mut Rng, book: &[u8], others: &[Vec<u8>]) -> Vec<u8> {
    let mut all = records(book);
    for _ in 0..=rng.below(2) {
        // The first record and each half's header say the most.
        let headers: Vec<usize> = (0..all.len())
            .filter(|&i| all[i].get(16..20) == Some(b"MOBI") || all[i].starts_with(b"INDX"))
            .collect();
        let i = if !headers.is_empty() && !rng.one_in(3) {
            *rng.pick(&headers)
        } else {
            rng.below(all.len())
        };
        match rng.below(12) {
            0 => {
                all.remove(i);
            }
            1 => {
                let copy = all[rng.below(all.len())].clone();
                all[i] = copy;
            }
            _ => all[i] = mutate_bytes(rng, &all[i], others),
        }
        if all.is_empty() {
            break;
        }
    }
    with_records(book, &all)
}

fn converting(
    name: &str,
    extension: &'static str,
    limits: Limits,
    converter: impl Converter + Send + Sync + 'static,
    seeds: &[Vec<u8>],
    generate: impl FnMut(&mut Rng) -> Vec<u8>,
) {
    let dir = Arc::new(tempfile::tempdir().expect("a temporary directory"));
    run(name, limits, seeds, generate, move |input| {
        let path = dir.path().join(format!("in.{extension}"));
        std::fs::write(&path, input).expect("writing the input");
        let _ = converter.convert(&path, &dir.path().join("out"));
    });
}

fn amazon(name: &str, file: &str, limits: Limits) {
    let book = fixture(file);
    let seeds = vec![book.clone()];
    let others = vec![book.clone(), fixture("amazon/combo.mobi")];
    converting(name, "mobi", limits, InProcess, &seeds, move |rng| {
        if rng.one_in(3) {
            mutate_bytes(rng, &book, &others)
        } else {
            mutate_records(rng, &book, &others)
        }
    });
}

fn azw3_books(limits: Limits) {
    amazon("azw3", "amazon/book.azw3", limits);
}

fn old_mobi_books(limits: Limits) {
    amazon("mobi6", "amazon/old.mobi", limits);
}

fn combo_books(limits: Limits) {
    amazon("combo", "amazon/combo.mobi", limits);
}

/// There is no KFX fixture, so boko writes one from the EPUB.
fn kfx_seed(epub: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("in.epub");
    std::fs::write(&path, epub).expect("writing the seed");
    let book = boko::Book::open_format(Path::new(&path), boko::Format::Epub).expect("a good EPUB");
    let mut out = std::io::Cursor::new(Vec::new());
    book.export(boko::Format::Kfx, &mut out)
        .expect("writing KFX");
    out.into_inner()
}

fn kfx_books(limits: Limits) {
    let seeds: Vec<Vec<u8>> = ["epub/minimal.epub", "reader/long.epub"]
        .iter()
        .map(|path| kfx_seed(&fixture(path)))
        .collect();
    let others = seeds.clone();
    converting("kfx", "kfx", limits, InProcess, &seeds, move |rng| {
        let seed = rng.pick(&others).clone();
        mutate_bytes(rng, &seed, &others)
    });
}

fn epubs_to_azw3(limits: Limits) {
    let books: Vec<_> = [
        "epub/minimal.epub",
        "reader/hostile.epub",
        "reader/long.epub",
    ]
    .iter()
    .map(|path| fixture(path))
    .collect();
    let entries: Vec<_> = books.iter().map(|book| read_zip(book)).collect();
    converting(
        "epub-to-azw3",
        "epub",
        limits,
        EpubToAzw3,
        &books,
        move |rng| {
            let book = rng.pick(&entries);
            mutate_zip(rng, book)
        },
    );
}

fuzz_targets! {
    azw3: 600 => azw3_books;
    mobi6: 500 => old_mobi_books;
    combo: 300 => combo_books;
    kfx: 500 => kfx_books;
    epub_to_azw3: 200 => epubs_to_azw3;
}
