//! Mutated Kindle files must give an error or less data, never a panic, a
//! hang or runaway memory. See `engineering/fuzzing.md`.

use parallax_device_kindle::{apnx, clippings, krds, mobi, text};
use parallax_testkit::{Limits, fixture, fuzz_targets, mutate_bytes, mutate_text, run};

fn value_int(out: &mut Vec<u8>, n: i32) {
    out.push(1);
    out.extend_from_slice(&n.to_be_bytes());
}

fn utf(out: &mut Vec<u8>, s: &str) {
    out.push(0);
    out.extend_from_slice(&u16::try_from(s.len()).expect("short").to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn value_text(out: &mut Vec<u8>, s: &str) {
    out.push(3);
    utf(out, s);
}

fn object(out: &mut Vec<u8>, name: &str, body: impl FnOnce(&mut Vec<u8>)) {
    out.push(0xFE);
    utf(out, name);
    body(out);
    out.push(0xFF);
}

fn krds_seed() -> Vec<u8> {
    let mut out = b"\x00\x00\x00\x00\x00\x1A\xB1\x26".to_vec();
    value_int(&mut out, 1);
    value_int(&mut out, 3);
    object(&mut out, "lpr", |o| {
        value_int(o, 2);
        value_text(o, "4600");
    });
    object(&mut out, "timer.model", |o| {
        value_int(o, 1);
        value_int(o, 600_000);
        value_int(o, 1500);
    });
    object(&mut out, "annotation.cache.object", |o| {
        value_int(o, 1);
        value_int(o, 2);
        object(o, "saved.avl.interval.tree", |o| {
            value_int(o, 1);
            object(o, "annotation.personal.note", |o| {
                value_text(o, "180");
                value_text(o, "190");
                value_int(o, 5);
                value_int(o, 5);
                value_text(o, "");
                value_text(o, "A thought");
            });
        });
    });
    out
}

fn krds_files(limits: Limits) {
    let seeds = vec![krds_seed()];
    let others = seeds.clone();
    run(
        "krds",
        limits,
        &seeds,
        move |rng| match rng.below(20) {
            0 => {
                // Structures nested far deeper than a Kindle writes.
                let mut deep = others[0][..18].to_vec();
                for _ in 0..*rng.pick(&[100, 10_000, 200_000]) {
                    deep.extend_from_slice(b"\xFE\x01");
                }
                deep
            }
            _ => mutate_bytes(rng, &others[0], &others),
        },
        |input| {
            let data = krds::reading_data([input]);
            for annotation in &data.annotations {
                annotation.id();
            }
        },
    );
}

fn books() -> Vec<Vec<u8>> {
    ["amazon/book.azw3", "amazon/old.mobi", "amazon/combo.mobi"]
        .map(fixture)
        .to_vec()
}

fn read_book(input: &[u8]) {
    let layout = mobi::FixedLayout {
        width: 1264,
        height: 1680,
        rtl: true,
        portrait: false,
    };
    mobi::record_offsets(input);
    mobi::needed_len(input);
    mobi::exth_records(input);
    if let Some(out) = mobi::with_fixed_layout(input, &layout) {
        mobi::parse(&out);
    }
    if let Some(header) = mobi::parse(input) {
        header.thumbnail_name();
        mobi::cover(input, &header);
        let pages = apnx::pages(input, &header);
        apnx::build(&header, &pages, "abcdef01");
    }
    if let Some(text) = text::extract(input) {
        text::passage(&text, 0, u64::MAX);
        text::passage(&text, text.len() as u64 / 2, text.len() as u64);
    }
}

fn mobi_files(limits: Limits) {
    let seeds = books();
    let others = seeds.clone();
    run(
        "mobi",
        limits,
        &seeds,
        move |rng| {
            let seed = rng.pick(&others).clone();
            mutate_bytes(rng, &seed, &others)
        },
        read_book,
    );
}

const CLIPPINGS: &str = "\u{feff}The Enchiridion (Epictetus)\r\n- Your Highlight on page 3 | Location 41-43 | Added on Monday, 3 November 2025 21:04:10\r\n\r\nSome things are in our control and others not.\r\n==========\r\nMeditations (Vol. 2) (Marcus Aurelius)\r\n- Your Note on Location 43 | Added on Monday, 3 November 2025 21:05:00\r\n\r\nRemember &amp; this.\r\n==========\r\n";

fn clippings_files(limits: Limits) {
    run(
        "clippings",
        limits,
        &[CLIPPINGS.as_bytes().to_vec()],
        |rng| mutate_text(rng, CLIPPINGS).into_bytes(),
        |input| {
            let content = String::from_utf8_lossy(input);
            for clipping in clippings::parse(&content) {
                clippings::id(&clipping);
            }
            text::passage(input, 0, input.len() as u64);
        },
    );
}

fuzz_targets! {
    krds: 1500 => krds_files;
    mobi: 400 => mobi_files;
    clippings: 1500 => clippings_files;
}
