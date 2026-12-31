//! Mutated comics must give an error or fewer pages, never a panic, a hang or
//! runaway memory. See `engineering/fuzzing.md`.

use std::io::Cursor;
use std::sync::Arc;

use parallax_comic::{
    Cbz, ComicInfo, convert_to_cbz, natural_cmp, parse_file_name, pdf_to_cbz, shape, sniff,
    write_comic_info,
};
use parallax_testkit::{
    Entry, Limits, Rng, build_zip, fixture, fuzz_targets, mutate_bytes, mutate_text, mutate_xml,
    mutate_zip, run,
};

const INFO: &str = r#"<?xml version="1.0"?><ComicInfo><Title>Road</Title><Series>Fixture</Series><Number>1</Number><Year>2020</Year><Writer>A, B</Writer><Manga>YesAndRightToLeft</Manga><Pages><Page Image="0" Type="FrontCover" Bookmark="One"/><Page Image="2" Bookmark="Two"/></Pages></ComicInfo>"#;

fn image(format: image::ImageFormat) -> Vec<u8> {
    let pixels = image::RgbImage::from_fn(24, 36, |x, y| {
        image::Rgb([x.to_le_bytes()[0], y.to_le_bytes()[0], 128])
    });
    let mut out = Cursor::new(Vec::new());
    pixels.write_to(&mut out, format).expect("encoding");
    out.into_inner()
}

/// Writes the input to a file in a temporary directory and hands over both.
fn on_disk(
    extension: &'static str,
    target: impl Fn(&std::path::Path, &std::path::Path) + Send + Sync + 'static,
) -> impl Fn(&[u8]) + Send + Sync + 'static {
    let dir = Arc::new(tempfile::tempdir().expect("a temporary directory"));
    move |input| {
        let path = dir.path().join(format!("in.{extension}"));
        std::fs::write(&path, input).expect("writing the input");
        target(&path, &dir.path().join("out.cbz"));
    }
}

fn cbz_files(limits: Limits) {
    let png = image(image::ImageFormat::Png);
    let entries = vec![
        Entry::new("Book/p1.png", png.clone()),
        Entry::new("Book/p2.jpg", image(image::ImageFormat::Jpeg)),
        Entry::new("Book/Chapter 2/p3.png", png),
        Entry::new("Book/notes.txt", "notes"),
        Entry::new("ComicInfo.xml", INFO),
    ];
    let seeds = vec![build_zip(&entries)];
    run(
        "cbz",
        limits,
        &seeds,
        move |rng| mutate_zip(rng, &entries),
        on_disk("cbz", |path, out| {
            let _ = sniff(path);
            let Ok(mut cbz) = Cbz::open(path) else { return };
            cbz.chapters();
            cbz.cover_index();
            for page in 0..cbz.pages().len().min(32) {
                let _ = cbz.page_dimensions(page);
                let _ = cbz.read_page(page);
            }
            if let Some(info) = cbz.comic_info() {
                let _ = std::fs::copy(path, out);
                let _ = write_comic_info(out, info);
            }
        }),
    );
}

fn comic_info(limits: Limits) {
    run(
        "comicinfo",
        limits,
        &[INFO.as_bytes().to_vec()],
        |rng| {
            if rng.one_in(50) {
                // As much as an archive's ComicInfo.xml may hold.
                let many = match rng.below(3) {
                    0 => (0..90_000).map(|i| format!("<a{i}>x</a{i}>")).collect(),
                    1 => format!(
                        "<Writer>{}</Writer>",
                        (0..150_000).map(|i| format!("{i},")).collect::<String>()
                    ),
                    _ => format!(
                        "<Pages>{}</Pages>",
                        r#"<Page Image="1" Bookmark="b"/>"#.repeat(30_000)
                    ),
                };
                format!("<ComicInfo>{many}</ComicInfo>").into_bytes()
            } else {
                mutate_xml(rng, INFO).into_bytes()
            }
        },
        |input| {
            if let Ok(info) = ComicInfo::parse(&String::from_utf8_lossy(input)) {
                info.credits();
                info.front_cover();
                info.manga();
                info.year();
                let _ = ComicInfo::parse(&info.to_xml());
            }
        },
    );
}

fn file_names(limits: Limits) {
    let name = "[Group] Series Name - v01 c012.5 #3 - Title (2019) (Digital).cbz";
    run(
        "file-names",
        limits,
        &[name.as_bytes().to_vec()],
        |rng| mutate_text(rng, name).into_bytes(),
        |input| {
            let name = String::from_utf8_lossy(input);
            parse_file_name(&name);
            natural_cmp(&name, &name[name.ceil_char_boundary(name.len() / 2)..]);
        },
    );
}

/// Changes to a file of `seeds`, for the binary formats.
fn mutated(seeds: &[Vec<u8>]) -> impl FnMut(&mut Rng) -> Vec<u8> + use<> {
    let seeds = seeds.to_vec();
    move |rng| {
        let seed = rng.pick(&seeds).clone();
        mutate_bytes(rng, &seed, &seeds)
    }
}

fn seven_zip(limits: Limits) {
    let seeds = vec![
        fixture("comics/sample.cb7"),
        fixture("book-archives/books.7z"),
    ];
    run(
        "cb7",
        limits,
        &seeds,
        mutated(&seeds),
        on_disk("cb7", |path, out| {
            let _ = convert_to_cbz(path, out);
        }),
    );
}

/// A small PDF with a correct cross-reference table: a scanned page and a
/// drawn one.
fn pdf_seed() -> Vec<u8> {
    let stream = |dict: &str, data: &[u8]| {
        let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream");
        out
    };
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 24 36] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
        stream(
            "/Type /XObject /Subtype /Image /Width 24 /Height 36 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode",
            &image(image::ImageFormat::Jpeg),
        ),
        stream("", b"q 24 0 0 36 0 0 cm /Im0 Do Q"),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 20 30] /Resources << /XObject << /Fax 9 0 R /Form 10 0 R >> /ExtGState << /GS 11 0 R >> /Pattern << /Pat 12 0 R >> >> /Contents 7 0 R >>".to_vec(),
        stream("", b"0.2 0.4 0.8 rg 2 2 16 26 re f 4 w /GS gs 3 3 m 17 27 l S q 16 0 0 16 2 2 cm /Fax Do Q /Form Do"),
        b"<< /Title (The Long Road) /Author <FEFF004100720074> >>".to_vec(),
        // Sixteen white lines, fax encoded.
        stream(
            "/Type /XObject /Subtype /Image /Width 16 /Height 16 /ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 16 /Rows 16 >>",
            &[0xff, 0xff],
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 20 30]",
            b"[2 1] 0 d 1 1 m 19 29 l S",
        ),
        b"<< /Type /ExtGState /D [[3 2] 0] >>".to_vec(),
        stream(
            "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 10 10] /XStep 10 /YStep 10",
            b"0 0 5 5 re f",
        ),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R /Info 8 0 R >>\nstartxref\n{xref}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

fn pdf_files(limits: Limits) {
    let seeds = vec![pdf_seed()];
    run(
        "pdf",
        limits,
        &seeds,
        mutated(&seeds),
        on_disk("pdf", |path, out| {
            let _ = pdf_to_cbz(path, out);
        }),
    );
}

fn page_images(limits: Limits) {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    let seeds: Vec<Vec<u8>> = [Png, Jpeg, Gif, WebP].map(image).to_vec();
    run("page-images", limits, &seeds, mutated(&seeds), |input| {
        shape::image_dimensions(input);
    });
}

fuzz_targets! {
    cbz: 200 => cbz_files;
    comicinfo: 500 => comic_info;
    names: 2000 => file_names;
    cb7: 500 => seven_zip;
    pdf: 100 => pdf_files;
    images: 2000 => page_images;
}
