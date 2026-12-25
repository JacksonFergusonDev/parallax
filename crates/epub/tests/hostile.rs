//! Files that once hung the app, closed it or made it run out of memory.

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use parallax_epub::positions::cfi_for_quote;
use parallax_epub::{Epub, MetadataEdit, repairs, strip_kobo_markup};
use zip::write::SimpleFileOptions;

const CONTAINER: &str =
    r#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#;

fn book(dir: &tempfile::TempDir, opf: &str, files: &[(&str, &str)]) -> PathBuf {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, data: &str| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    };
    add("META-INF/container.xml", CONTAINER);
    add("content.opf", opf);
    for (name, data) in files {
        add(name, data);
    }
    let path = dir.path().join("book.epub");
    std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    path
}

fn package(manifest: &str, spine: &str) -> String {
    format!(
        r#"<package version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
    )
}

fn page(id: usize, href: &str) -> String {
    format!(r#"<item id="p{id}" href="{href}" media-type="application/xhtml+xml"/>"#)
}

fn quickly<T>(work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let result = work();
    assert!(started.elapsed() < Duration::from_secs(20), "took too long");
    result
}

#[test]
fn a_self_closing_metadata_element_is_an_error_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r"<package><x></x><y/>
<metadata/><manifest></manifest></package>";
    let path = book(&dir, opf, &[]);
    let edit = MetadataEdit {
        title: "New".into(),
        ..MetadataEdit::default()
    };
    let out = dir.path().join("out.epub");
    assert!(
        Epub::open(&path)
            .unwrap()
            .write_with_metadata(&edit, &out)
            .is_err()
    );
}

#[test]
fn entities_that_expand_into_gigabytes_are_not_expanded() {
    let dir = tempfile::tempdir().unwrap();
    let chapter = format!(
        r#"<!DOCTYPE html [<!ENTITY a "{}">]><html><body><a href="gone">{}</a></body></html>"#,
        "a".repeat(1 << 16),
        "&a;".repeat(1 << 16),
    );
    let opf = package(&page(1, "c.xhtml"), r#"<itemref idref="p1"/>"#);
    let path = book(&dir, &opf, &[("c.xhtml", &chapter)]);
    quickly(|| {
        assert_eq!(repairs(&path).unwrap().counts.unlinked, 0);
        strip_kobo_markup(&path, &dir.path().join("out.epub")).unwrap();
    });
}

#[test]
fn deeply_nested_chapters_are_skipped_and_merely_deep_ones_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let chapter = |depth: usize| {
        format!(
            r#"<html><body>{}<span class="koboSpan" id="kobo.1.1">x</span>{}</body></html>"#,
            "<i>x".repeat(depth),
            "</i>".repeat(depth)
        )
    };
    let opf = package(
        &format!("{}{}", page(1, "deep.xhtml"), page(2, "absurd.xhtml")),
        r#"<itemref idref="p1"/><itemref idref="p2"/>"#,
    );
    let path = book(
        &dir,
        &opf,
        &[
            ("deep.xhtml", &chapter(600)),
            ("absurd.xhtml", &chapter(30_000)),
        ],
    );
    let report = strip_kobo_markup(&path, &dir.path().join("out.epub")).unwrap();
    assert_eq!((report.cleaned, report.unparsable), (1, 1));
}

#[test]
fn an_entry_that_expands_past_the_limit_is_not_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    // A package document that reads fine, but for its size.
    let huge = format!("{}{}", package("", ""), " ".repeat(64 << 20));
    let path = book(&dir, &huge, &[]);
    let error = Epub::open(&path).err().unwrap().to_string();
    assert!(error.contains("too large"), "{error}");
}

#[test]
fn a_book_listing_thousands_of_people_is_read_and_edited() {
    let dir = tempfile::tempdir().unwrap();
    let people: String = (0..30_000)
        .map(|i| {
            format!(
                r##"<dc:creator id="c{i}">P {i}</dc:creator><meta refines="#c{i}" property="role">trl</meta>"##
            )
        })
        .collect();
    let opf = package("", "").replace("</metadata>", &format!("{people}</metadata>"));
    let path = book(&dir, &opf, &[]);
    quickly(|| {
        let epub = Epub::open(&path).unwrap();
        assert_eq!(epub.metadata().contributors.len(), 30_000);
        let edit = MetadataEdit {
            title: "New".into(),
            ..MetadataEdit::default()
        };
        epub.write_with_metadata(&edit, &dir.path().join("out.epub"))
            .unwrap();
    });
}

#[test]
fn thousands_of_leftover_files_are_left_out_quickly() {
    let dir = tempfile::tempdir().unwrap();
    // Every leftover file against every manifest item is twelve billion
    // comparisons, so this can't pass by being done the slow way.
    let manifest: String = (0..200_000)
        .map(|i| page(i, &format!("{i:06}.xhtml")))
        .collect();
    let clutter: Vec<String> = (0..60_000).map(|i| format!("__MACOSX/{i:06}")).collect();
    let files: Vec<_> = clutter.iter().map(|name| (name.as_str(), "")).collect();
    let path = book(&dir, &package(&manifest, ""), &files);
    let out = dir.path().join("out.epub");
    quickly(|| {
        Epub::open(&path)
            .unwrap()
            .write(&MetadataEdit::default(), None, &out)
            .unwrap();
    });
}

#[test]
fn thousands_of_manifest_items_and_broken_links_finish() {
    let dir = tempfile::tempdir().unwrap();
    let manifest: String = (0..40_000).map(|i| page(i, "c.xhtml")).collect();
    let spine: String = (0..40_000)
        .map(|i| format!(r#"<itemref idref="p{i}"/>"#))
        .collect();
    let links: String = (0..20_000)
        .map(|i| format!(r#"<img src="gone{i}.png"/>"#))
        .collect();
    let chapter = format!("<html><body>{links}</body></html>");
    let path = book(&dir, &package(&manifest, &spine), &[("c.xhtml", &chapter)]);
    quickly(|| {
        Epub::open(&path).unwrap().extent().unwrap();
        repairs(&path).unwrap();
        strip_kobo_markup(&path, &dir.path().join("out.epub")).unwrap();
    });
}

#[test]
fn a_chapter_listed_twice_counts_twice() {
    let dir = tempfile::tempdir().unwrap();
    let opf = |spine| package(&page(1, "c.xhtml"), spine);
    let chapter = "<html><body><p>one two three</p></body></html>";
    let words = |spine| {
        let path = book(&dir, &opf(spine), &[("c.xhtml", chapter)]);
        Epub::open(&path).unwrap().extent().unwrap().words
    };
    assert_eq!(words(r#"<itemref idref="p1"/>"#), 3);
    assert_eq!(words(r#"<itemref idref="p1"/><itemref idref="p1"/>"#), 6);
}

#[test]
fn a_very_long_spine_is_searched_once() {
    let dir = tempfile::tempdir().unwrap();
    let opf = package(
        &page(1, "c.xhtml"),
        &r#"<itemref idref="p1"/>"#.repeat(20_000),
    );
    let chapter = "<html><body><p>Some words to look for here.</p></body></html>";
    let path = book(&dir, &opf, &[("c.xhtml", chapter)]);
    quickly(|| {
        for _ in 0..20 {
            cfi_for_quote(&path, "other.xhtml", "Some words to look for").unwrap();
            assert!(
                cfi_for_quote(&path, "c.xhtml", "Some words to look for")
                    .unwrap()
                    .is_some()
            );
        }
    });
}
