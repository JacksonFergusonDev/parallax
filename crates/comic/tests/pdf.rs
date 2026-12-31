//! PDF comics: scanned pages copied out unchanged, other pages drawn.

use std::io::Cursor;
use std::path::Path;

use parallax_comic::{Cbz, SkipReason, is_pdf, pdf_to_cbz};

/// A small PDF built object by object, with a correct cross-reference table.
fn pdf(objects: &[Vec<u8>], info: Option<usize>) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    let info = info.map_or(String::new(), |i| format!(" /Info {i} 0 R"));
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R{info} >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([
            u8::try_from(x * 4 % 256).unwrap(),
            u8::try_from(y * 3 % 256).unwrap(),
            128,
        ])
    });
    let mut out = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&image)
        .unwrap();
    out.into_inner()
}

/// Two pages: a full-page scan, then vector art with no images.
fn comic_pdf(scan: &[u8]) -> Vec<u8> {
    let vector = b"0.2 0.4 0.8 rg 20 20 160 260 re f 0 0 0 RG 4 w 30 30 m 170 270 l S";
    pdf(
        &[
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
            stream(
                "/Type /XObject /Subtype /Image /Width 400 /Height 600 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode",
                scan,
            ),
            stream("", b"q 200 0 0 300 0 0 cm /Im0 Do Q"),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 7 0 R >>".to_vec(),
            stream("", vector),
            b"<< /Title (The Long Road) /Author <FEFF004100720074> >>".to_vec(),
        ],
        Some(8),
    )
}

#[test]
fn scans_are_copied_and_other_pages_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let scan = jpeg(400, 600);
    let src = dir.path().join("Road.pdf");
    std::fs::write(&src, comic_pdf(&scan)).unwrap();
    assert!(is_pdf(&src));
    assert!(!is_pdf(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("Cargo.toml")
            .as_path()
    ));

    let dest = dir.path().join("Road.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 2);
    assert!(converted.comic_info);
    assert!(converted.skipped.is_empty());

    let mut cbz = Cbz::open(&dest).unwrap();
    assert_eq!(cbz.pages().len(), 2);
    // The scan is the same bytes as in the PDF.
    assert_eq!(cbz.read_page(0).unwrap(), scan);
    // The vector page is drawn at the default size, blue in the middle.
    let drawn = image::load_from_memory(&cbz.read_page(1).unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(drawn.height(), 2560);
    assert_eq!(drawn.width(), 2560 * 200 / 300);
    let px = drawn.get_pixel(drawn.width() / 4, drawn.height() / 2);
    assert!(px[2] > 150 && px[0] < 100, "{px:?}");
    let corner = drawn.get_pixel(2, 2);
    assert!(corner.0.iter().all(|&c| c > 240), "{corner:?}");

    let info = cbz.comic_info().unwrap();
    assert_eq!(info.title(), Some("The Long Road"));
    assert_eq!(info.get("Writer"), Some("Art"));
}

#[test]
fn a_page_that_cant_be_read_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    // The second page's image claims to be a JPEG but isn't one.
    let mut bytes = comic_pdf(b"not a jpeg");
    let src = dir.path().join("broken.pdf");
    // Also make the vector page reference a missing object.
    let text = String::from_utf8_lossy(&bytes).replace("/Contents 7 0 R", "/Contents 9 0 R");
    bytes = text.into_bytes();
    std::fs::write(&src, &bytes).unwrap();
    let dest = dir.path().join("broken.cbz");
    match pdf_to_cbz(&src, &dest) {
        Ok(converted) => {
            assert!(converted.pages >= 1);
            assert!(
                converted
                    .skipped
                    .iter()
                    .all(|s| s.reason == SkipReason::Unreadable)
            );
        }
        Err(e) => assert!(matches!(e, parallax_comic::Error::NoPages(_)), "{e}"),
    }
}

#[test]
fn rejects_files_that_arent_pdfs() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("x.pdf");
    std::fs::write(&src, b"%PDF-1.4 but nothing else").unwrap();
    let err = pdf_to_cbz(&src, &dir.path().join("x.cbz")).unwrap_err();
    assert!(
        matches!(
            err,
            parallax_comic::Error::Damaged { .. } | parallax_comic::Error::NoPages(_)
        ),
        "{err}"
    );
    assert!(!dir.path().join("x.cbz").exists());
    let mut leftover = String::new();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let mut name = entry.unwrap().file_name().to_string_lossy().into_owned();
        name.push('\n');
        leftover.push_str(&name);
    }
    assert_eq!(leftover.trim(), "x.pdf");
}

#[test]
fn a_page_larger_than_the_drawing_limit_is_drawn_smaller() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Poster.pdf");
    let data = pdf(
        &[
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 14400 7200] /Contents 4 0 R >>".to_vec(),
            stream("", b"0 0 0 rg 0 0 7000 7000 re f"),
        ],
        None,
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("Poster.cbz");
    assert_eq!(pdf_to_cbz(&src, &dest).unwrap().pages, 1);
    let size = Cbz::open(&dest)
        .unwrap()
        .page_dimensions(0)
        .unwrap()
        .unwrap();
    assert_eq!(size, (6000, 3000));
}

/// Builds a two-page PDF: page 1 is a normal vector page (so conversion
/// succeeds with 1 page when page 2 is rejected as too costly), and page 2 is
/// constructed from `page2_objects`.
fn pdf_with_hostile_second_page(
    page2_resources: &str,
    page2_contents: &[u8],
    extra_objects: &[Vec<u8>],
) -> Vec<u8> {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>".to_vec(),
        stream("", b"0.2 0.4 0.8 rg 10 10 80 80 re f"),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << {page2_resources} >> /Contents 6 0 R >>"
        )
        .into_bytes(),
        stream("", page2_contents),
    ];
    objects.extend_from_slice(extra_objects);
    pdf(&objects, None)
}

#[test]
fn skips_dash_bomb_inside_form_xobject() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("form-bomb.pdf");
    let data = pdf_with_hostile_second_page(
        "/XObject << /F1 7 0 R >>",
        b"/F1 Do",
        &[stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100]",
            b"[0.000001] 0 d 0 0 m 1000 0 l S",
        )],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");
}

#[test]
fn skips_dash_bomb_via_extgstate() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("extgstate-bomb.pdf");
    let data = pdf_with_hostile_second_page(
        "/ExtGState << /GS1 7 0 R >>",
        b"/GS1 gs 0 0 m 1000 0 l S",
        &[b"<< /Type /ExtGState /D [[0.000001] 0] >>".to_vec()],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");
}

#[test]
fn skips_tiling_pattern_bomb() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("pattern-bomb.pdf");
    let data = pdf_with_hostile_second_page(
        "/Pattern << /P1 7 0 R >>",
        b"/Pattern cs /P1 scn 0 0 100 100 re f",
        &[stream(
            "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 1 1] /XStep 0.001 /YStep 0.001",
            b"[0.1] 0 d 0 0 m 1 0 l S",
        )],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");
}

#[test]
fn skips_cyclic_form_xobjects_without_stack_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("cyclic-form.pdf");
    // Mutual cycle: F1 -> F2 -> F1.
    let data = pdf_with_hostile_second_page(
        "/XObject << /F1 7 0 R /F2 8 0 R >>",
        b"/F1 Do",
        &[
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /F2 8 0 R >> >>",
                b"/F2 Do",
            ),
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /F1 7 0 R >> >>",
                b"/F1 Do",
            ),
        ],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");

    // Self-referential cycle: F1 -> F1.
    let self_src = dir.path().join("self-cyclic-form.pdf");
    let self_data = pdf_with_hostile_second_page(
        "/XObject << /F1 7 0 R >>",
        b"/F1 Do",
        &[stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /F1 7 0 R >> >>",
            b"/F1 Do",
        )],
    );
    std::fs::write(&self_src, self_data).unwrap();
    let self_dest = dir.path().join("self-out.cbz");
    let self_converted = pdf_to_cbz(&self_src, &self_dest).unwrap();
    assert_eq!(self_converted.pages, 1);
    assert_eq!(self_converted.skipped.len(), 1);
    assert_eq!(self_converted.skipped[0].name, "page 2");
}

#[test]
fn benign_form_extgstate_and_pattern_still_render() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("benign-complex.pdf");
    let data = pdf_with_hostile_second_page(
        "/XObject << /F1 7 0 R >> /ExtGState << /GS1 8 0 R >> /Pattern << /P1 9 0 R >>",
        b"/GS1 gs 10 10 m 90 90 l S /F1 Do",
        &[
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 100 100]",
                b"0.1 0.5 0.2 rg 20 20 60 60 re f",
            ),
            b"<< /Type /ExtGState /D [[4 2] 0] >>".to_vec(),
            stream(
                "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 20 20] /XStep 20 /YStep 20",
                b"0 0 10 10 re f",
            ),
        ],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 2);
    assert!(converted.skipped.is_empty());
}

#[test]
fn skips_non_dashed_micro_tiling_pattern_bomb() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("non-dashed-pattern.pdf");
    let data = pdf_with_hostile_second_page(
        "/Pattern << /P1 7 0 R >>",
        b"/Pattern cs /P1 scn 0 0 100 100 re f",
        &[stream(
            "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 1 1] /XStep 0.01 /YStep 0.01",
            b"0 0 0.5 0.5 re f",
        )],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");
}

#[test]
fn skips_tiling_pattern_bomb_hidden_after_64_dummies() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("hidden-pattern.pdf");
    let mut entries = String::new();
    for i in 0..70 {
        entries.push_str(&format!("/D{i} 7 0 R "));
    }
    entries.push_str("/Bomb 8 0 R");
    let data = pdf_with_hostile_second_page(
        &format!("/Pattern << {entries} >>"),
        b"/Pattern cs /Bomb scn 0 0 100 100 re f",
        &[
            b"<< /PatternType 2 >>".to_vec(),
            stream(
                "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 1 1] /XStep 0.01 /YStep 0.01",
                b"0 0 0.5 0.5 re f",
            ),
        ],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 1);
    assert_eq!(converted.skipped.len(), 1);
    assert_eq!(converted.skipped[0].name, "page 2");
}

#[test]
fn skips_oversized_dash_array_and_oversized_image_smask() {
    let dir = tempfile::tempdir().unwrap();
    // Overly long dash array (>64 entries).
    let long_dash = format!("[{}] 0 d 0 0 m 10 0 l S", "1 ".repeat(70));
    let src1 = dir.path().join("long-dash.pdf");
    let data1 = pdf_with_hostile_second_page("", long_dash.as_bytes(), &[]);
    std::fs::write(&src1, data1).unwrap();
    let converted1 = pdf_to_cbz(&src1, &dir.path().join("out1.cbz")).unwrap();
    assert_eq!(converted1.pages, 1);
    assert_eq!(converted1.skipped.len(), 1);

    // Oversized image SMask.
    let src2 = dir.path().join("huge-smask.pdf");
    let data2 = pdf_with_hostile_second_page(
        "/XObject << /Im0 7 0 R >>",
        b"100 0 0 100 0 0 cm /Im0 Do",
        &[
            stream(
                "/Type /XObject /Subtype /Image /Width 16 /Height 16 /ColorSpace /DeviceRGB /BitsPerComponent 8 /SMask 8 0 R",
                &[0u8; 16],
            ),
            stream(
                "/Type /XObject /Subtype /Image /Width 200000 /Height 16 /ColorSpace /DeviceGray /BitsPerComponent 8",
                &[0u8; 16],
            ),
        ],
    );
    std::fs::write(&src2, data2).unwrap();
    let converted2 = pdf_to_cbz(&src2, &dir.path().join("out2.cbz")).unwrap();
    assert_eq!(converted2.pages, 1);
    assert_eq!(converted2.skipped.len(), 1);
}

#[test]
fn benign_repeated_form_xobject_over_260_times_still_renders() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("repeated-icon.pdf");
    let calls = "/Icon Do\n".repeat(280);
    let data = pdf_with_hostile_second_page(
        "/XObject << /Icon 7 0 R >>",
        calls.as_bytes(),
        &[stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 10 10]",
            b"0.1 0.5 0.2 rg 0 0 5 5 re f",
        )],
    );
    std::fs::write(&src, data).unwrap();
    let dest = dir.path().join("out.cbz");
    let converted = pdf_to_cbz(&src, &dest).unwrap();
    assert_eq!(converted.pages, 2);
    assert!(converted.skipped.is_empty());
}
