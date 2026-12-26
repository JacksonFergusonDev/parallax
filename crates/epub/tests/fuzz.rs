//! Mutated EPUBs must give an error or a partial answer, never a panic, a
//! hang or runaway memory. See `engineering/fuzzing.md`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parallax_epub::positions::{
    KoboHighlight, KoboSpanPoint, cfi_for_quote, kobo_highlight_locations, kobo_place_for_quote,
    kobo_span_text, reader_anchor_for_kobo_bookmark,
};
use parallax_epub::{
    BookFile, Cover, Epub, MetadataEdit, each_section, has_drm, inspect, is_clutter, repairs,
    section_text, strip_kobo_markup,
};
use parallax_testkit::{
    Entry, Limits, build_zip, fixture, fuzz_targets, mutate_zip, read_zip, run,
};

const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const OPF: &str = r##"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:identifier id="id">urn:uuid:0b1e1f8a-3c2d-4e5f-8a9b-0c1d2e3f4a5b</dc:identifier>
    <dc:title>A Long Walk</dc:title>
    <dc:creator id="a">Ann Author</dc:creator>
    <meta refines="#a" property="role">aut</meta>
    <dc:contributor opf:role="trl">Tom Translator</dc:contributor>
    <dc:subject>Walking</dc:subject>
    <dc:date>2020-01-02</dc:date>
    <meta name="cover" content="img"/>
    <meta property="belongs-to-collection" id="s">Walks</meta>
    <meta refines="#s" property="group-position">2</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="c1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/two%20b.xhtml" media-type="application/xhtml+xml"/>
    <item id="img" href="images/cover.png" media-type="image/png" properties="cover-image"/>
    <item id="kobostylehacks" href="kobo.css" media-type="text/css"/>
  </manifest>
  <spine toc="ncx"><itemref idref="c1" id="r1"/><itemref idref="c2"/></spine>
</package>"##;

const NAV: &str = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li><li><a href="gone.xhtml">Gone</a></li></ol></nav><nav epub:type="page-list"><ol><li><a href="text/one.xhtml#p1">1</a></li></ol></nav></body></html>"#;

const ONE: &str = r#"<?xml version="1.0"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title><style class="kobostylehacks">p{}</style></head><body><div id="book-columns"><div id="book-inner"><p><span class="koboSpan" id="kobo.1.1">The road went on for a very long way indeed, past the old mill.</span> <span class="koboSpan" id="kobo.1.2">Nobody walked it any more &amp; the grass grew.</span></p><p><img src="../Images/Cover.png" alt="cover"/><a href="www.example.com">site</a><a href="missing.xhtml">lost</a></p></div></div></body></html>"#;

const TWO: &str = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p><span class="koboSpan" id="kobo.2.1">Further along, the path turned north toward the hills.</span></p><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="../images/cover.png"/></svg></body></html>"#;

fn entries() -> Vec<Entry> {
    let png = read_zip(&fixture("reader/hostile.epub"))
        .into_iter()
        .find(|e| e.name == "covers/cover.png" || e.data.starts_with(b"\x89PNG"))
        .map_or_else(|| b"\x89PNG\r\n\x1a\n".to_vec(), |e| e.data);
    vec![
        Entry::new("mimetype", "application/epub+zip"),
        Entry::new("META-INF/container.xml", CONTAINER),
        Entry::new(
            "META-INF/encryption.xml",
            r#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></EncryptedData></encryption>"#,
        ),
        Entry::new("OEBPS/content.opf", OPF),
        Entry::new("OEBPS/nav.xhtml", NAV),
        Entry::new(
            "OEBPS/toc.ncx",
            "<ncx><pageList><pageTarget/></pageList></ncx>",
        ),
        Entry::new("OEBPS/text/one.xhtml", ONE),
        Entry::new("OEBPS/text/two b.xhtml", TWO),
        Entry::new("OEBPS/images/cover.png", png),
        Entry::new("OEBPS/kobo.css", "p{}"),
    ]
}

/// Runs `target` on the bytes as a file in a temporary directory.
fn epubs(name: &str, limits: Limits, target: fn(&Path, &Path)) {
    let ours = entries();
    let mut books: Vec<Vec<Entry>> = vec![ours.clone()];
    let mut seeds = vec![build_zip(&ours)];
    for path in [
        "epub/minimal.epub",
        "reader/hostile.epub",
        "reader/long.epub",
    ] {
        let bytes = fixture(path);
        books.push(read_zip(&bytes));
        seeds.push(bytes);
    }
    let dir = Arc::new(tempfile::tempdir().expect("a temporary directory"));
    let good: PathBuf = dir.path().join("good.epub");
    std::fs::write(&good, &seeds[0]).expect("writing the seed");
    run(
        name,
        limits,
        &seeds,
        move |rng| {
            // Mostly the synthetic book, which has the most to damage.
            let book = if rng.one_in(2) {
                0
            } else {
                rng.below(books.len())
            };
            mutate_zip(rng, &books[book])
        },
        move |input| {
            let path = dir.path().join("book.epub");
            std::fs::write(&path, input).expect("writing the input");
            target(&path, &good);
        },
    );
}

fn read(path: &Path, _good: &Path) {
    if let Ok(epub) = Epub::open(path) {
        epub.metadata();
        epub.cover_media_type();
        let _ = epub.cover();
        let _ = epub.extent();
    }
    let _ = inspect(path);
    let _ = has_drm(path);
    let _ = repairs(path);
    if let Ok(mut book) = BookFile::open_repaired(path)
        && let Ok(entries) = book.entries()
    {
        for entry in entries.iter().take(64) {
            is_clutter(&entry.name);
            let _ = book.read(&entry.name);
        }
    }
}

fn write(path: &Path, _good: &Path) {
    let out = path.with_extension("out");
    let _ = strip_kobo_markup(path, &out);
    let edit = MetadataEdit {
        title: "New <Title>".into(),
        authors: vec!["Some One".into()],
        contributors: Some(Vec::new()),
        series: Some("Series".into()),
        series_index: Some("3".into()),
        tags: vec!["a & b".into()],
    };
    let Ok(epub) = Epub::open(path).and_then(Epub::repaired) else {
        return;
    };
    let _ = epub.write_with_metadata(&edit, &out);
    for media_type in ["image/png", "image/jpeg"] {
        let cover = Cover {
            data: vec![1, 2, 3],
            media_type: media_type.into(),
        };
        if epub.write(&edit, Some(&cover), &out).is_ok() {
            let _ = Epub::open(&out).map(|e| e.metadata());
        }
    }
}

/// The input plays the device's copy and, in turn, the library's.
fn places(path: &Path, good: &Path) {
    let chapter = "OEBPS/text/one.xhtml";
    let quote = "Nobody walked it any more & the grass grew.";
    for (device, library) in [(path, good), (good, path), (path, path)] {
        for bookmark in [
            "OEBPS/text/one.xhtml#kobo.1.2",
            "OEBPS/text/one.xhtml#kobo.1.1:7",
            "one.xhtml",
            "OEBPS/text/one.xhtml#point(/1/4/2/2/2/1:4)",
        ] {
            let _ = reader_anchor_for_kobo_bookmark(device, library, bookmark);
        }
        let point = |span, offset| KoboSpanPoint { span, offset };
        let highlights = [
            KoboHighlight {
                chapter,
                start: point("kobo.1.1", 4),
                end: point("kobo.1.2", 6),
                text: "road went on for a very long way indeed, past the old mill. Nobody",
            },
            KoboHighlight {
                chapter,
                start: point("kobo.1.2", 0),
                end: point("kobo.1.2", 6),
                text: "Nobody",
            },
        ];
        let _ = kobo_highlight_locations(library, device, &highlights);
    }
    let _ = cfi_for_quote(path, chapter, quote);
    let _ = kobo_place_for_quote(path, "one.xhtml", quote);
    let _ = kobo_span_text(path, chapter, "kobo.1.1:3");
}

/// The words search indexes. A result is found by its block's number when its
/// section is read back alone, so both readings must agree.
fn words(path: &Path, _good: &Path) {
    let mut sections = Vec::new();
    if each_section(path, |section| sections.push(section)).is_err() {
        return;
    }
    for section in sections.iter().take(64) {
        // The whole-book limits may have cut the first reading short.
        let alone = section_text(path, &section.href).unwrap_or_default();
        assert!(
            alone.starts_with(&section.blocks),
            "{} reads differently alone",
            section.href
        );
    }
}

fn reading(limits: Limits) {
    epubs("epub-read", limits, read);
}

fn writing(limits: Limits) {
    epubs("epub-write", limits, write);
}

fn positions(limits: Limits) {
    epubs("epub-positions", limits, places);
}

fn searching(limits: Limits) {
    epubs("epub-text", limits, words);
}

fuzz_targets! {
    epub_read: 400 => reading;
    epub_write: 300 => writing;
    epub_positions: 300 => positions;
    epub_text: 400 => searching;
}
