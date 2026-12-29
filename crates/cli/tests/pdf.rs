//! PDFs are read in a child of the real program, as the app does, so that a
//! hostile one can't take it down or use all the computer's memory.

use std::path::Path;
use std::process::{Command, Output};

/// A one-page PDF drawing `content`, with `extra` objects numbered from 5 and
/// `resources` naming them.
fn pdf(content: &str, resources: &str, extra: &[String]) -> Vec<u8> {
    let stream = |dict: &str, data: &str| {
        format!(
            "<< {dict} /Length {} >>\nstream\n{data}\nendstream",
            data.len()
        )
    };
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 60 90] /Resources << {resources} >> /Contents 4 0 R >>"
        ),
        stream("", content),
    ];
    objects.extend_from_slice(extra);
    let mut out = "%PDF-1.4\n".to_owned();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let count = objects.len() + 1;
    out += &format!("xref\n0 {count}\n0000000000 65535 f \n");
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

fn add(root: &Path, data: &[u8], memory_mb: u32) -> Output {
    let file = root.join("Comic.pdf");
    std::fs::write(&file, data).unwrap();
    Command::new(env!("CARGO_BIN_EXE_parallax-cli"))
        .args(["library", "--library"])
        .arg(root.join("library"))
        .arg("add")
        .arg(&file)
        .env("NO_COLOR", "1")
        .env("PARALLAX_PDF_MEMORY_MB", memory_mb.to_string())
        .output()
        .unwrap()
}

fn refused(data: &[u8], memory_mb: u32, why: &str) {
    let dir = tempfile::tempdir().unwrap();
    let out = add(dir.path(), data, memory_mb);
    let said = String::from_utf8_lossy(&out.stderr) + String::from_utf8_lossy(&out.stdout);
    assert!(said.contains(why), "{said}");
}

#[test]
fn a_drawn_page_is_added_through_the_child_process() {
    let dir = tempfile::tempdir().unwrap();
    let data = pdf("[3 2] 0 d 3 3 m 50 20 l S", "", &[]);
    let out = add(dir.path(), &data, 2000);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("added #1"), "{out:?}");
}

/// Billions of dashes: the page is left out before anything is drawn.
#[test]
fn a_line_of_endless_dashes_is_not_drawn() {
    let data = pdf("[3 2] 0 d 3 3 m 100000000 20 l S", "", &[]);
    refused(&data, 1000, "has no pages");
}

/// A fax-encoded image two billion pixels wide.
#[test]
fn an_impossibly_wide_fax_image_is_not_decoded() {
    let image = "<< /Type /XObject /Subtype /Image /Width 16 /Height 16 /ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 2147483647 /Rows 16 >> /Length 4 >>\nstream\nabcd\nendstream";
    let data = pdf(
        "60 0 0 90 0 0 cm /C Do",
        "/XObject << /C 5 0 R >>",
        &[image.to_owned()],
    );
    refused(&data, 1000, "has no pages");
}

/// Billions of dashes hidden inside a Form XObject: caught before drawing.
#[test]
fn a_form_xobject_dash_bomb_is_not_drawn() {
    let content = "[3 2] 0 d 3 3 m 100000000 20 l S";
    let form = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 60 90] /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    );
    let data = pdf("/F Do", "/XObject << /F 5 0 R >>", &[form]);
    refused(&data, 1000, "has no pages");
}

/// A legitimate drawing that still exceeds a tight child memory limit: the
/// child process stops with a memory error.
#[test]
fn a_child_that_needs_too_much_memory_is_stopped() {
    // Enough simple strokes to keep the renderer busy past one 20 ms check
    // while holding a full-resolution pixmap above a 1 MB limit.
    let content = "0 0 60 90 re f\n".repeat(4000);
    let data = pdf(&content, "", &[]);
    refused(&data, 1, "needed too much memory");
}
