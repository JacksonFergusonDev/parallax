//! Exporting highlights: every format, awkward names, and exporting again over
//! files that were edited.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use parallax_core::highlights::{
    BookHighlights, csv, escape, export_folder, file_stem, group, json, markdown,
};
use parallax_epub::Identifier;
use parallax_library::HighlightColor;
use parallax_library::{Book, BookId, FileHash, Highlight, Source};

fn book(id: BookId, title: &str, author: &str) -> Book {
    Book {
        id,
        title: title.into(),
        authors: vec![author.into()],
        contributors: None,
        series: Some("Dune Chronicles".into()),
        series_index: Some("1".into()),
        tags: vec![],
        language: None,
        publisher: None,
        published: None,
        description: None,
        metadata_origins: parallax_library::MetadataOrigins::new(),
        identifiers: vec![Identifier {
            scheme: Some("ISBN".into()),
            value: "9780441013593".into(),
        }],
        words: None,
        pages: None,
        pages_estimated: true,
        original_name: "b.epub".into(),
        file_size: 1,
        format: parallax_library::Format::Epub,
        kind: parallax_library::Kind::Book,
        direction: parallax_library::Direction::Ltr,
        has_cover: false,
        custom_cover: false,
        cover_upscaled: false,
        repaired: false,
        added_at: String::new(),
        modified_at: String::new(),
    }
}

fn highlight(book_id: BookId, key: &str, text: &str) -> Highlight {
    Highlight {
        key: key.into(),
        book_id,
        text: Some(text.into()),
        note: None,
        chapter: Some("Book One".into()),
        color: None,
        sources: vec![Source::Kobo],
        created: Some("2026-10-20T20:00:00Z".into()),
        modified: None,
        on_device: Some(true),
        position: 0,
        place: None,
    }
}

fn ids(books: &[Book]) -> HashMap<BookId, FileHash> {
    books
        .iter()
        .map(|b| {
            (
                b.id,
                format!("{:016x}{}", b.id.get(), "0".repeat(48)).into(),
            )
        })
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn run(dir: &Path, books: &[Book], items: &[Highlight]) -> parallax_core::highlights::FolderReport {
    export_folder(dir, &group(books, items), &ids(books)).unwrap()
}

#[test]
fn writes_a_file_for_each_book() {
    let dir = tempfile::tempdir().unwrap();
    let books = [book(BookId::new(1), "Dune", "Frank Herbert")];
    let mut removed = highlight(BookId::new(1), "b", "Line one\nLine two");
    removed.chapter = None;
    removed.note = Some("A note".into());
    removed.sources = vec![Source::Kobo, Source::Parallax];
    removed.on_device = Some(false);
    let report = run(
        dir.path(),
        &books,
        &[highlight(BookId::new(1), "a", "Fear."), removed],
    );
    assert_eq!(report.created, ["Dune - Frank Herbert.md"]);
    let text = fs::read_to_string(dir.path().join(&report.created[0])).unwrap();
    for expected in [
        "---\ntitle: \"Dune\"\nauthors: [\"Frank Herbert\"]\nseries: \"Dune Chronicles\"\nseries_index: \"1\"\nidentifiers:\n  - \"isbn:9780441013593\"\nparallax_book: ",
        "\nparallax_checksum: \"",
        "# Dune\n\nFrank Herbert\n",
        // Without a chapter comes before the first heading.
        "Frank Herbert\n\n> Line one\n> Line two\n\nA note\n\n*Kobo and Parallax · 2026-10-20 · removed from the device*\n\n## Book One\n\n> Fear.\n\n*Kobo · 2026-10-20*\n",
    ] {
        assert!(text.contains(expected), "{expected:?} not in {text}");
    }
}

#[test]
fn exporting_again_updates_only_files_left_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let books = [book(BookId::new(1), "Dune", "Frank Herbert")];
    let first = [highlight(BookId::new(1), "a", "One.")];
    let name = run(dir.path(), &books, &first).created.remove(0);
    let path = dir.path().join(&name);

    let again = run(dir.path(), &books, &first);
    assert_eq!(again.unchanged, std::slice::from_ref(&name));

    let two = [
        highlight(BookId::new(1), "a", "One."),
        highlight(BookId::new(1), "b", "Two."),
    ];
    let report = run(dir.path(), &books, &two);
    assert_eq!(report.updated, std::slice::from_ref(&name));
    assert!(fs::read_to_string(&path).unwrap().contains("> Two."));

    let mine = fs::read_to_string(&path).unwrap() + "\nMy own thoughts.\n";
    fs::write(&path, &mine).unwrap();
    // Nothing new: the edited file is enough.
    let report = run(dir.path(), &books, &two);
    assert_eq!(report.unchanged, std::slice::from_ref(&name));
    assert_eq!(names(dir.path()), std::slice::from_ref(&name));

    // Something new: it goes beside the edited file.
    let three = [
        highlight(BookId::new(1), "a", "One."),
        highlight(BookId::new(1), "c", "Three."),
    ];
    let report = run(dir.path(), &books, &three);
    assert_eq!(report.kept.len(), 1);
    assert_eq!(report.kept[0].file, name);
    let beside = report.kept[0].written_as.clone();
    assert_eq!(beside, "Dune - Frank Herbert (new export).md");
    assert_eq!(fs::read_to_string(&path).unwrap(), mine);

    // The copy beside it is Parallax's to update.
    let report = run(dir.path(), &books, &two[..1]);
    assert_eq!(report.updated, std::slice::from_ref(&beside));

    // Unless that was edited too.
    fs::write(
        dir.path().join(&beside),
        "---\nparallax_book: \"0000000000000000\"\n---\nedited\n",
    )
    .unwrap();
    let report = run(dir.path(), &books, &three);
    assert_eq!(
        report.kept[0].written_as,
        "Dune - Frank Herbert (new export 2).md"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), mine);
}

#[test]
fn a_changed_line_ending_or_a_rename_is_respected() {
    let dir = tempfile::tempdir().unwrap();
    let mut books = [book(BookId::new(1), "Dune", "Frank Herbert")];
    let name = run(
        dir.path(),
        &books,
        &[highlight(BookId::new(1), "a", "One.")],
    )
    .created
    .remove(0);
    fs::rename(dir.path().join(&name), dir.path().join("Mine.md")).unwrap();
    books[0].title = "Dune, revised".into();
    let report = run(
        dir.path(),
        &books,
        &[highlight(BookId::new(1), "a", "One.")],
    );
    assert_eq!(report.updated, ["Mine.md"], "found by its id, not its name");

    let crlf = fs::read_to_string(dir.path().join("Mine.md"))
        .unwrap()
        .replace('\n', "\r\n");
    fs::write(dir.path().join("Mine.md"), &crlf).unwrap();
    let report = run(
        dir.path(),
        &books,
        &[highlight(BookId::new(1), "a", "Changed.")],
    );
    assert_eq!(report.kept[0].file, "Mine.md");
    assert_eq!(
        fs::read_to_string(dir.path().join("Mine.md")).unwrap(),
        crlf
    );
}

#[test]
fn never_writes_over_a_file_it_did_not_make() {
    let dir = tempfile::tempdir().unwrap();
    // Differs only in case, which macOS and Windows treat as the same file.
    fs::write(dir.path().join("dune - frank herbert.md"), "my notes").unwrap();
    let books = [book(BookId::new(1), "Dune", "Frank Herbert")];
    let report = run(
        dir.path(),
        &books,
        &[highlight(BookId::new(1), "a", "One.")],
    );
    assert_eq!(report.kept[0].written_as, "Dune - Frank Herbert (2).md");
    assert_eq!(
        fs::read_to_string(dir.path().join("dune - frank herbert.md")).unwrap(),
        "my notes"
    );
}

#[test]
fn books_with_the_same_title_get_their_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let books = [
        book(BookId::new(1), "Dune", "Frank Herbert"),
        book(BookId::new(2), "DUNE", "Frank Herbert"),
    ];
    let items = [
        highlight(BookId::new(1), "a", "One."),
        highlight(BookId::new(2), "b", "Two."),
    ];
    let report = run(dir.path(), &books, &items);
    assert_eq!(report.created.len(), 2);
    assert!(report.kept.is_empty());
    assert_eq!(names(dir.path()).len(), 2);
    let again = run(dir.path(), &books, &items);
    assert_eq!(again.unchanged.len(), 2);
}

#[test]
fn file_names_work_everywhere() {
    let stem = |title: &str| {
        let mut b = book(BookId::new(1), title, "A");
        b.authors.clear();
        file_stem(&b)
    };
    assert_eq!(
        stem("Who? What: \"Why\" <a/b\\c|d*> #1 [x]^"),
        "Who What Why a b c d 1 x"
    );
    assert_eq!(stem("CON"), "_CON");
    assert_eq!(stem("aux.draft"), "_aux.draft");
    assert_eq!(stem("com1"), "_com1");
    assert_eq!(stem("Comet"), "Comet");
    assert_eq!(stem("...hidden. . "), "hidden");
    assert_eq!(stem(" \u{7}/ "), "Untitled");
    let long = stem(&"é".repeat(400));
    assert!(long.len() <= 180 && long.chars().all(|c| c == 'é'));
}

#[test]
fn markdown_is_escaped() {
    assert_eq!(
        escape(
            "# not a heading\n- not a list\n12. nor this\n    nor code [[link]] <b> *x* %%hidden%% #tag"
        ),
        "\\# not a heading\n\\- not a list\n12\\. nor this\nnor code \\[\\[link\\]\\] \\<b\\> \\*x\\* \\%\\%hidden\\%\\% \\#tag"
    );
    let books = [book(BookId::new(1), "A *Title*", "An_Author")];
    let items = [highlight(BookId::new(1), "a", "> quoted")];
    let out = markdown(&group(&books, &items));
    assert!(out.contains("## A \\*Title\\*\n\nAn\\_Author\n"), "{out}");
    assert!(out.contains("> \\> quoted\n"), "{out}");
}

#[test]
fn json_and_csv_hold_every_field() {
    let books = [book(BookId::new(1), "Dune", "Frank Herbert")];
    let mut item = highlight(BookId::new(1), "a", "=HYPERLINK(\"x\")");
    item.note = Some("-2, and a \"quote\"\nover two lines".into());
    item.color = Some(HighlightColor::Blue);
    item.on_device = Some(false);
    let items = [item];
    let groups: Vec<BookHighlights> = group(&books, &items);

    let value: serde_json::Value = serde_json::from_str(&json(&groups)).unwrap();
    assert_eq!(value["books"][0]["title"], "Dune");
    assert_eq!(
        value["books"][0]["highlights"][0]["text"],
        "=HYPERLINK(\"x\")"
    );
    assert_eq!(value["books"][0]["highlights"][0]["sources"][0], "kobo");

    let text = csv(&groups).unwrap();
    let mut reader = ::csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let row = reader.records().next().unwrap().unwrap();
    assert_eq!(&row[0], "Dune");
    assert_eq!(&row[4], "'=HYPERLINK(\"x\")");
    assert_eq!(&row[5], "'-2, and a \"quote\"\nover two lines");
    assert_eq!(&row[6], "blue");
    assert_eq!(&row[10], "yes");
}

#[test]
fn books_with_the_same_title_are_each_updated_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let books = [
        book(BookId::new(1), "Dune", "A"),
        book(BookId::new(2), "Dune", "A"),
    ];
    let first = [
        highlight(BookId::new(1), "a", "One."),
        highlight(BookId::new(2), "b", "Two."),
    ];
    let created = run(dir.path(), &books, &first).created;
    assert_eq!(created, ["Dune - A.md", "Dune - A (2).md"]);
    let next = [
        highlight(BookId::new(1), "a", "One again."),
        highlight(BookId::new(2), "b", "Two again."),
    ];
    let report = run(dir.path(), &books, &next);
    assert_eq!(report.updated, created);
    let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
    assert!(read(&created[0]).contains("One again."));
    assert!(read(&created[1]).contains("Two again."));
}

#[test]
fn a_lone_carriage_return_starts_a_line() {
    assert_eq!(escape("a\r# b\r\n- c"), "a\n\\# b\n\\- c");
}

#[test]
fn web_addresses_keep_their_underscores() {
    assert_eq!(
        escape("_see_ https://a.example/Foo_bar_(x) www.b_c.example/_d_"),
        "\\_see\\_ https://a.example/Foo_bar_(x) www.b_c.example/_d_"
    );
    // Everything else stays neutralised, in an address too.
    assert_eq!(
        escape("http://x_y/[[z]]<img> `_`"),
        "http://x_y/\\[\\[z\\]\\]\\<img\\> \\`\\_\\`"
    );
}
