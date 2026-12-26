//! Conformance of edited exports, checked with the W3C validator in CI.

use std::fs::File;
use std::io::{Cursor, Write};
use std::path::Path;
use std::process::Command;

use parallax_epub::{Epub, MetadataEdit};
use parallax_library::{ImportOutcome, Library};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

const EPUB2: &str = r#"<package version="2.0" unique-identifier="uid" xmlns="http://www.idpf.org/2007/opf">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:61243ec5-02ed-4f76-98c9-b0125adb75ae</dc:identifier>
    <dc:title>The Station</dc:title><dc:creator>Test Author</dc:creator><dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="page" href="Text/chapter-%C3%A9.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="page"/></spine>
</package>"#;

const NCX: &str = r#"<ncx version="2005-1" xmlns="http://www.daisy.org/z3986/2005/ncx/">
  <head>
    <meta name="dtb:uid" content="urn:uuid:61243ec5-02ed-4f76-98c9-b0125adb75ae"/>
    <meta name="dtb:depth" content="1"/><meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>The Station</text></docTitle>
  <navMap><navPoint id="first" playOrder="1"><navLabel><text>Departure</text></navLabel>
    <content src="Text/chapter-%C3%A9.xhtml#opening"/>
  </navPoint></navMap>
</ncx>"#;

const EPUB3: &str = r##"<package version="3.0" unique-identifier="uid" xmlns="http://www.idpf.org/2007/opf">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:61243ec5-02ed-4f76-98c9-b0125adb75ae</dc:identifier>
    <dc:title id="original-title">The Station</dc:title>
    <meta refines="#original-title" property="title-type">main</meta>
    <dc:creator id="original-author">Test Author</dc:creator>
    <meta refines="#original-author" property="role" scheme="marc:relators">aut</meta>
    <dc:language>en</dc:language>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="page" href="Text/chapter-%C3%A9.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="page"/></spine>
</package>"##;

const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="en">
  <head><title>Contents</title></head>
  <body><nav epub:type="toc"><h1>Contents</h1>
    <ol><li><a href="Text/chapter-%C3%A9.xhtml#opening">Departure</a></li></ol>
  </nav></body>
</html>"#;

const PAGE: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en">
  <head><title>Departure</title></head>
  <body><h1 id="opening">Departure</h1><p>The first train left at dawn.</p></body>
</html>"#;

fn source_epub(path: &Path, opf: &str, nav_path: &str, nav: &str) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, contents) in [
        ("META-INF/container.xml", CONTAINER),
        ("EPUB/book.opf", opf),
        (nav_path, nav),
        ("EPUB/Text/chapter-é.xhtml", PAGE),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn validate(path: &Path) {
    let jar = std::env::var_os("EPUBCHECK_JAR").expect("set EPUBCHECK_JAR to the EPUBCheck jar");
    let result = Command::new("java")
        .arg("-jar")
        .arg(jar)
        .arg("--failonwarnings")
        .arg(path)
        .output()
        .expect("run EPUBCheck with Java from PATH");
    assert!(
        result.status.success(),
        "EPUBCheck rejected {}\n{}\n{}",
        path.display(),
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

fn validate_export(opf: &str, nav_path: &str, nav: &str) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.epub");
    source_epub(&source, opf, nav_path, nav);
    validate(&source);

    let mut library = Library::open(dir.path().join("library")).unwrap();
    let ImportOutcome::Added { book, .. } = library.import(&source).unwrap() else {
        panic!("expected a new book in the test library");
    };
    library
        .update(
            book.id,
            &MetadataEdit {
                title: "Departures & Arrivals".into(),
                authors: vec!["Renée Author".into(), "Other Author".into()],
                series: Some("Railway Stories".into()),
                series_index: Some("2.5".into()),
                tags: vec!["Travel".into()],
                contributors: None,
            },
        )
        .unwrap();
    let mut cover = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(24, 36, image::Rgb([15, 48, 80]))
        .write_to(&mut cover, image::ImageFormat::Png)
        .unwrap();
    library.set_cover(book.id, cover.get_ref()).unwrap();
    let output = dir.path().join("export.epub");
    library.export(book.id, &output).unwrap();

    let epub = Epub::open(&output).unwrap();
    assert_eq!(
        epub.metadata().title.as_deref(),
        Some("Departures & Arrivals")
    );
    let metadata = epub.metadata();
    assert_eq!(metadata.authors, ["Renée Author", "Other Author"]);
    assert_eq!(metadata.series.as_deref(), Some("Railway Stories"));
    assert_eq!(metadata.series_index.as_deref(), Some("2.5"));
    assert_eq!(epub.cover().unwrap().unwrap().media_type, "image/jpeg");
    validate(&output);
}

#[test]
#[ignore = "requires Java and EPUBCheck; run scripts/check_epub_exports.py"]
fn exported_epub2_with_ncx_conforms() {
    validate_export(EPUB2, "EPUB/toc.ncx", NCX);
}

#[test]
#[ignore = "requires Java and EPUBCheck; run scripts/check_epub_exports.py"]
fn exported_epub3_with_navigation_conforms() {
    validate_export(EPUB3, "EPUB/nav.xhtml", NAV);
}
