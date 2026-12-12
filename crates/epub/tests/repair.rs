//! Broken links and cover pages, put right in copies.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use parallax_epub::{BookFile, Epub, MetadataEdit, RepairCounts, inspect, repairs};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title><dc:identifier id="uid">x</dc:identifier></metadata>
  <manifest>
    <item id="cover" href="cover.jpeg" media-type="image/jpeg" properties="cover-image"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="cvi" href="OEBPS/xhtml/cvi.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1" href="OEBPS/xhtml/Chapter%201.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="OEBPS/xhtml/c2.xhtml" media-type="application/xhtml+xml"/>
    <item id="n1" href="OEBPS/one/notes.xhtml" media-type="application/xhtml+xml"/>
    <item id="n2" href="OEBPS/two/notes.xhtml" media-type="application/xhtml+xml"/>
    <item id="pic" href="OEBPS/images/Map.PNG" media-type="image/png"/>
  </manifest>
  <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
</package>"#;

fn page(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>A long title that isn't part of what the page shows</title></head><body>{body}</body></html>"#
    )
}

/// A book with these documents and everything else the manifest lists.
fn build(dir: &Path, documents: &[(&str, &str)]) -> PathBuf {
    let path = dir.join("b.epub");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    let mut add = |name: &str, data: &[u8]| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    };
    add("mimetype", b"application/epub+zip");
    add("META-INF/container.xml", CONTAINER.as_bytes());
    add("content.opf", OPF.as_bytes());
    add("cover.jpeg", b"jpeg");
    add("OEBPS/images/Map.PNG", b"png");
    for name in [
        "nav.xhtml",
        "OEBPS/xhtml/cvi.xhtml",
        "OEBPS/xhtml/Chapter 1.xhtml",
        "OEBPS/xhtml/c2.xhtml",
        "OEBPS/one/notes.xhtml",
        "OEBPS/two/notes.xhtml",
    ] {
        let body = documents
            .iter()
            .find(|(n, _)| *n == name)
            .map_or("<p>Text</p>", |(_, body)| *body);
        add(name, page(body).as_bytes());
    }
    zip.finish().unwrap();
    path
}

#[track_caller]
fn repaired(name: &str, body: &str) -> (String, RepairCounts) {
    let dir = tempfile::tempdir().unwrap();
    let found = repairs(&build(dir.path(), &[(name, body)])).unwrap();
    let text = found
        .documents
        .get(name)
        .map_or_else(|| page(body), Clone::clone);
    let start = text.find("<body>").unwrap() + 6;
    let end = text.rfind("</body>").unwrap();
    (text[start..end].to_owned(), found.counts)
}

#[test]
fn a_cover_page_shows_the_books_cover_again() {
    for body in [
        r#"<div><img alt="" src="../images/Brow_epub_cvi_r1.jpg"/></div>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="../images/9780316539876.jpg"/></svg>"#,
        r#"<section epub:type="cover"><img src="gone.jpg"/><p>Cover</p></section>"#,
    ] {
        let (text, counts) = repaired("OEBPS/xhtml/c2.xhtml", body);
        assert!(text.contains(r#"="../../cover.jpeg""#), "{text}");
        assert_eq!(counts.covers, 1);
        assert_eq!(counts.remaining, 0);
    }
}

#[test]
fn a_missing_picture_in_the_text_isnt_taken_for_the_cover() {
    for body in [
        r#"<img src="../images/plate.jpg"/>"#.to_owned(),
        format!(r#"<p>{}</p><img src="cover-art.jpg"/>"#, "word ".repeat(30)),
        r#"<img src="../images/cover-art.jpg"/><img src="../images/Map.PNG"/>"#.to_owned(),
    ] {
        let (text, counts) = repaired("OEBPS/xhtml/c2.xhtml", &body);
        assert_eq!(text, body);
        assert_eq!(
            counts,
            RepairCounts {
                remaining: 1,
                ..RepairCounts::default()
            }
        );
    }
}

#[test]
fn wrong_paths_point_at_the_file_they_mean() {
    for (broken, fixed) in [
        // The wrong folder, with the place in the document kept.
        ("xhtml/c2.xhtml#p_2", "c2.xhtml#p_2"),
        // The wrong case, and a name that needs encoding.
        ("chapter%201.xhtml", "Chapter%201.xhtml"),
        // Another extension.
        ("c2.html#a&amp;b", "c2.xhtml#a&amp;b"),
        // Two files share the name; only one is in the right folder.
        ("one/notes.xhtml", "../one/notes.xhtml"),
    ] {
        let (text, counts) = repaired(
            "OEBPS/xhtml/cvi.xhtml",
            &format!(r#"<a id="k" href="{broken}">Go</a>"#),
        );
        assert_eq!(text, format!(r#"<a id="k" href="{fixed}">Go</a>"#));
        assert_eq!(counts.paths, 1);
    }
    let (text, _) = repaired("OEBPS/xhtml/c2.xhtml", r"<p>Map <img src='map.png'/></p>");
    assert_eq!(text, r"<p>Map <img src='../images/Map.PNG'/></p>");
    let (text, _) = repaired(
        "OEBPS/xhtml/c2.xhtml",
        r#"<a href="www.example.com/a">Site</a>"#,
    );
    assert_eq!(text, r#"<a href="http://www.example.com/a">Site</a>"#);
}

#[test]
fn links_to_nothing_keep_their_text() {
    for target in ["gone.xhtml#x", "Text", "notes.xhtml"] {
        let (text, counts) = repaired(
            "OEBPS/xhtml/c2.xhtml",
            &format!(r#"<p>See <a class="n" href="{target}"><i>note</i> 4</a>.</p>"#),
        );
        assert_eq!(text, r#"<p>See <a class="n"><i>note</i> 4</a>.</p>"#);
        assert_eq!(counts.unlinked, 1);
    }
}

#[test]
fn navigation_entries_to_nothing_are_left_out() {
    let (text, counts) = repaired(
        "nav.xhtml",
        r#"<nav epub:type="page-list"><ol><li><a href="xhtml/gone.xhtml">1</a></li><li><a href="xhtml/c2.xhtml#p2">2</a></li></ol></nav><nav epub:type="landmarks"><ol><li><a href="gone.xhtml">Cover</a></li></ol></nav>"#,
    );
    assert_eq!(
        text,
        // The last entry of a list stays, without its link.
        r#"<nav epub:type="page-list"><ol><li><a href="OEBPS/xhtml/c2.xhtml#p2">2</a></li></ol></nav><nav epub:type="landmarks"><ol><li><a>Cover</a></li></ol></nav>"#
    );
    assert_eq!((counts.paths, counts.unlinked), (1, 2));
}

#[test]
fn working_links_and_documents_that_arent_xml_are_left_alone() {
    for body in [
        r##"<a href="c2.xhtml#n1">a</a><a href="#top">b</a><a href="https://example.com/x.html">c</a><a name="x">d</a>"##,
        r#"<a href="gone.xhtml">unclosed<br></a>"#,
    ] {
        let (text, counts) = repaired("OEBPS/xhtml/cvi.xhtml", body);
        assert_eq!(text, body);
        assert_eq!(counts, RepairCounts::default());
    }
}

#[test]
fn repairs_reach_copies_and_the_reader_but_not_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let body = r#"<a href="xhtml/c2.xhtml">Go</a>"#;
    let path = build(dir.path(), &[("OEBPS/xhtml/cvi.xhtml", body)]);
    let before = fs::read(&path).unwrap();
    let edit = MetadataEdit {
        title: "T".into(),
        ..MetadataEdit::default()
    };
    let out = dir.path().join("out.epub");
    Epub::open(&path)
        .unwrap()
        .write_with_metadata(&edit, &out)
        .unwrap();
    assert_eq!(inspect(&out).unwrap().broken_links.len(), 1);
    Epub::open(&path)
        .unwrap()
        .repaired()
        .unwrap()
        .write_with_metadata(&edit, &out)
        .unwrap();
    assert!(inspect(&out).unwrap().broken_links.is_empty());

    let mut book = BookFile::open_repaired(&path).unwrap();
    let text = book.read("OEBPS/xhtml/cvi.xhtml").unwrap();
    assert_eq!(text, page(r#"<a href="c2.xhtml">Go</a>"#).as_bytes());
    let listed = book
        .entries()
        .unwrap()
        .into_iter()
        .find(|e| e.name == "OEBPS/xhtml/cvi.xhtml")
        .unwrap();
    assert_eq!(listed.size, text.len() as u64);
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn multibyte_filenames_and_non_image_media_on_cover_pages_are_safe() {
    // 10-byte stem ending in a 2-byte UTF-8 character must not panic in names_cover.
    let (text, counts) = repaired(
        "OEBPS/xhtml/c2.xhtml",
        r#"<img src="../images/chapter1é.jpg"/>"#,
    );
    assert_eq!(text, r#"<img src="../images/chapter1é.jpg"/>"#);
    assert_eq!(counts.remaining, 1);

    // Broken audio on a cover page must not be rewritten to the cover image.
    let body = r#"<section epub:type="cover"><img src="../images/Map.PNG"/><audio src="gone.mp3"/></section>"#;
    let (text, counts) = repaired("OEBPS/xhtml/c2.xhtml", body);
    assert_eq!(text, body);
    assert_eq!(counts.covers, 0);
    assert_eq!(counts.remaining, 1);
}
