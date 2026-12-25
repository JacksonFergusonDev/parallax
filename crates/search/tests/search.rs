//! The index against real libraries in temporary folders.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use parallax_library::{ImportOutcome, Library};
use parallax_search::{Options, Results, Search};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// Writes an EPUB whose chapters are each a list of paragraphs.
fn epub(path: &Path, title: &str, chapters: &[&[&str]]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    let mut put = |name: &str, body: &str| {
        zip.start_file(name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    put("mimetype", "application/epub+zip");
    put(
        "META-INF/container.xml",
        r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
    );
    let ids: Vec<usize> = (1..=chapters.len()).collect();
    let items: String = ids
        .iter()
        .map(|i| {
            format!(r#"<item id="c{i}" href="c{i}.xhtml" media-type="application/xhtml+xml"/>"#)
        })
        .collect();
    let spine: String = ids
        .iter()
        .map(|i| format!(r#"<itemref idref="c{i}"/>"#))
        .collect();
    put(
        "book.opf",
        &format!(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>A Writer</dc:creator></metadata><manifest>{items}<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest><spine toc="ncx">{spine}</spine></package>"#
        ),
    );
    let points: String = ids
        .iter()
        .map(|i| {
            format!(r#"<navPoint><navLabel><text>Chapter {i}</text></navLabel><content src="c{i}.xhtml"/></navPoint>"#)
        })
        .collect();
    put("toc.ncx", &format!("<ncx><navMap>{points}</navMap></ncx>"));
    for (i, paragraphs) in ids.iter().zip(chapters) {
        let body: String = paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect();
        put(
            &format!("c{i}.xhtml"),
            &format!("<html><head><title>x</title></head><body>{body}</body></html>"),
        );
    }
    zip.finish().unwrap();
}

struct Fixture {
    dir: tempfile::TempDir,
    library: Library,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let fixture = Self { dir, library };
        fixture.turn(true);
        fixture
    }

    fn turn(&self, on: bool) {
        self.library
            .set_setting(parallax_search::SETTING, parallax_search::setting_value(on))
            .unwrap();
    }

    fn add(&mut self, title: &str, chapters: &[&[&str]]) -> i64 {
        let path = self.dir.path().join(format!("{title}.epub"));
        epub(&path, title, chapters);
        match self.library.import(&path).unwrap() {
            ImportOutcome::Added { book, .. } | ImportOutcome::AlreadyInLibrary { book } => book.id,
        }
    }

    fn search(&self) -> Search {
        Search::new(self.library.root())
    }

    fn find(&self, query: &str) -> Results {
        self.search().search(query, &Options::default()).unwrap()
    }

    fn sync(&self) -> parallax_search::Synced {
        self.search().sync(|_, _| true).unwrap()
    }
}

fn titles(results: &Results) -> Vec<&str> {
    results.books.iter().map(|b| b.title.as_str()).collect()
}

fn library() -> (Fixture, i64, i64) {
    let mut f = Fixture::new();
    let harbor = f.add(
        "The Harbor",
        &[
            &["The lighthouse keeper never slept on stormy nights."],
            &[
                "“Call me when the tide turns,” she said, très calme.",
                "我们在海边看日出。",
            ],
        ],
    );
    let orchard = f.add(
        "The Orchard",
        &[&["Apples fell all night, and the keeper of the orchard slept."]],
    );
    f.sync();
    (f, harbor, orchard)
}

#[test]
fn finds_a_line_and_says_where_it_is() {
    let (f, harbor, _) = library();
    let found = f.find("tide turns");
    assert_eq!(titles(&found), ["The Harbor"]);
    let book = &found.books[0];
    assert_eq!(
        (book.book_id, book.matches, book.authors.as_slice()),
        (harbor, 1, &["A Writer".to_owned()][..])
    );
    let passage = &book.passages[0];
    assert_eq!(passage.href, "c2.xhtml");
    assert_eq!(passage.chapter.as_deref(), Some("Chapter 2"));
    assert!(passage.quote.contains("when the tide turns"));
    assert!(passage.fraction > 0.3 && passage.fraction < 0.9);
    let hits: Vec<_> = passage
        .snippet
        .iter()
        .filter(|p| p.hit)
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(hits, ["tide", "turns"]);
    assert_eq!(found.status.books, 2);
    assert_eq!(found.status.indexed, 2);
}

#[test]
fn matches_phrases_prefixes_accents_and_unspaced_text() {
    let (f, ..) = library();
    assert_eq!(titles(&f.find("LIGHTH")), ["The Harbor"]);
    assert_eq!(titles(&f.find("tres CALME")), ["The Harbor"]);
    assert_eq!(titles(&f.find("\"stormy nights\"")), ["The Harbor"]);
    assert!(f.find("\"nights stormy\"").books.is_empty());
    assert_eq!(titles(&f.find("海边看")), ["The Harbor"]);
    // Both books have every word; the one with them together comes first.
    assert_eq!(titles(&f.find("keeper slept"))[0], "The Harbor");
    assert_eq!(titles(&f.find("keeper of the orchard"))[0], "The Orchard");
}

#[test]
fn a_half_remembered_line_still_finds_it() {
    let (f, ..) = library();
    let found = f.find("lighthouse keeper never dozed ");
    assert!(found.relaxed);
    assert_eq!(titles(&found)[0], "The Harbor");
    assert!(!f.find("tide turns").relaxed);
    assert!(f.find("zebra quilt ").books.is_empty());
}

#[test]
fn hostile_queries_are_only_words() {
    let (f, ..) = library();
    for query in [
        "",
        " ",
        "\"",
        "\"\"\"",
        "*",
        "a*b",
        "NEAR(",
        "AND OR NOT",
        "title:keeper",
        "keeper) OR (1=1",
        "'; DROP TABLE books; --",
        "^keeper -slept +x {y} [z]",
        "\u{0}\u{1}\u{feff}",
        "😀😀",
        &"long ".repeat(10_000),
        &"\"".repeat(999),
    ] {
        f.search()
            .search(query, &Options::default())
            .unwrap_or_else(|e| panic!("{query:?}: {e}"));
    }
    assert_eq!(f.find("keeper").books.len(), 2);
}

#[test]
fn pages_books_and_passages() {
    let mut f = Fixture::new();
    let lines: Vec<String> = (0..9)
        .map(|i| format!("Line {i} mentions the sea."))
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let id = f.add("Long", &[&lines]);
    f.add("Short", &[&["The sea."]]);
    f.add("Dry", &[&["Nothing wet."]]);
    f.sync();
    let first = f
        .search()
        .search(
            "sea",
            &Options {
                limit: 1,
                ..Options::default()
            },
        )
        .unwrap();
    assert_eq!((first.total_books, first.total_matches), (2, 10));
    assert_eq!(first.books.len(), 1);
    let second = f
        .search()
        .search(
            "sea",
            &Options {
                limit: 1,
                offset: 1,
                ..Options::default()
            },
        )
        .unwrap();
    assert_ne!(first.books[0].book_id, second.books[0].book_id);

    let mut seen = Vec::new();
    for offset in [0, 4, 8] {
        let page = f
            .search()
            .search(
                "sea",
                &Options {
                    book: Some(id),
                    offset,
                    passages: 4,
                    ..Options::default()
                },
            )
            .unwrap();
        assert_eq!(page.books[0].matches, 9);
        seen.extend(page.books[0].passages.iter().map(|p| p.quote.clone()));
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 9);
}

#[test]
fn follows_books_as_they_are_added_removed_and_reverted() {
    let (mut f, harbor, _) = library();
    assert_eq!(f.sync(), parallax_search::Synced::default());

    f.add("Later", &[&["A new comet appeared."]]);
    assert_eq!(f.find("comet").status.pending(), 1);
    assert_eq!(f.sync().added, 1);
    assert_eq!(titles(&f.find("comet")), ["Later"]);

    f.library.snapshot("remove", None).unwrap();
    f.library.remove(harbor).unwrap();
    // Gone from results at once, before the index catches up.
    assert!(f.find("lighthouse").books.is_empty());
    assert_eq!(f.sync().removed, 1);

    let snapshot = f.library.snapshots()[0].file.clone();
    f.library.restore_snapshot(&snapshot).unwrap();
    f.sync();
    assert_eq!(titles(&f.find("lighthouse")), ["The Harbor"]);
    let kept: Vec<_> = fs::read_dir(f.library.root().join("snapshots"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(kept.iter().all(|n| !n.contains("search")), "{kept:?}");
}

#[test]
fn a_reused_id_gets_the_new_books_text() {
    let mut f = Fixture::new();
    let first = f.add("First", &[&["alpha"]]);
    f.sync();
    f.library.remove(first).unwrap();
    let second = f.add("Second", &[&["beta"]]);
    assert_eq!(first, second, "the id is reused");
    assert!(f.find("alpha").books.is_empty());
    let done = f.sync();
    assert_eq!((done.removed, done.added), (1, 1));
    assert!(f.find("alpha").books.is_empty());
    assert_eq!(titles(&f.find("beta")), ["Second"]);
}

#[test]
fn a_broken_book_does_not_stop_the_rest() {
    let mut f = Fixture::new();
    let broken = f.add("Broken", &[&["gone"]]);
    f.add("Fine", &[&["still here"]]);
    let file = f.library.book_file(broken);
    fs::write(&file, b"not a zip any more").unwrap();
    // As if it had been imported like that.
    let db = rusqlite::Connection::open(f.library.root().join("library.sqlite")).unwrap();
    db.execute(
        "UPDATE books SET file_hash = ?1 WHERE id = ?2",
        rusqlite::params![parallax_library::file_hash(&file).unwrap(), broken],
    )
    .unwrap();
    drop(db);
    let done = f.sync();
    assert_eq!((done.added, done.failed), (1, 1));
    assert_eq!(titles(&f.find("here")), ["Fine"]);
    let status = f.search().status().unwrap();
    assert_eq!((status.failed, status.pending()), (1, 0));
    assert_eq!(f.sync().failed, 0, "it isn't retried every time");
}

#[test]
fn a_book_without_words_is_done_with() {
    let mut f = Fixture::new();
    f.add("Pictures", &[&["<img src='a.jpg'/>"]]);
    assert_eq!(f.sync().added, 1);
    assert_eq!(f.search().status().unwrap().pending(), 0);
}

#[test]
fn stopping_part_way_is_picked_up_later() {
    let mut f = Fixture::new();
    for i in 0..4 {
        f.add(&format!("B{i}"), &[&[&format!("shared text {i}")]]);
    }
    let done = f.search().sync(|done, _| done < 2).unwrap();
    assert!(done.cancelled);
    assert_eq!(done.added, 2);
    assert_eq!(f.search().status().unwrap().pending(), 2);
    assert_eq!(f.sync().added, 2);
    assert_eq!(f.find("shared").total_books, 4);
}

#[test]
fn a_damaged_or_outdated_index_is_rebuilt() {
    let (f, ..) = library();
    let index = f.library.root().join("search.sqlite");
    let rebuilt = |what: &str| {
        assert!(f.find("lighthouse").books.is_empty(), "{what}: starts over");
        assert_eq!(f.sync().added, 2, "{what}");
        assert_eq!(titles(&f.find("lighthouse")), ["The Harbor"], "{what}");
    };
    fs::remove_file(&index).unwrap();
    rebuilt("missing");

    fs::write(&index, b"not a database, not even close ".repeat(100)).unwrap();
    rebuilt("garbage");

    let db = rusqlite::Connection::open(&index).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    drop(db);
    rebuilt("an older version");

    let db = rusqlite::Connection::open(&index).unwrap();
    db.execute_batch("DROP TABLE sections").unwrap();
    drop(db);
    rebuilt("a missing table");

    // Found only when a result is read.
    let db = rusqlite::Connection::open(&index).unwrap();
    db.execute("UPDATE sections SET href = x'00010203'", [])
        .unwrap();
    drop(db);
    assert!(f.find("lighthouse").books.is_empty(), "nonsense in a row");
    assert_eq!(f.sync().added, 2);

    let mut bytes = fs::read(&index).unwrap();
    let middle = bytes.len() / 2;
    bytes[100..middle].fill(0x5a);
    fs::write(&index, bytes).unwrap();
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(f.library.root().join(format!("search.sqlite{suffix}")));
    }
    f.find("lighthouse");
    f.sync();
    assert_eq!(titles(&f.find("lighthouse")), ["The Harbor"], "torn pages");
}

#[test]
fn indexing_and_searching_at_once() {
    let mut f = Fixture::new();
    for i in 0..30 {
        f.add(&format!("B{i:02}"), &[&[&format!("common words and {i}")]]);
    }
    let root = f.library.root().to_path_buf();
    std::thread::scope(|scope| {
        // As the app and the CLI would, each with its own handles.
        for _ in 0..3 {
            scope.spawn(|| Search::new(&root).sync(|_, _| true).unwrap());
        }
        for _ in 0..3 {
            scope.spawn(|| {
                for _ in 0..20 {
                    let found = Search::new(&root)
                        .search("common", &Options::default())
                        .unwrap();
                    assert!(found.total_books <= 30);
                }
            });
        }
    });
    let found = f.find("common");
    assert_eq!((found.total_books, found.total_matches), (30, 30));
}

#[test]
fn a_library_that_is_not_there_has_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let search = Search::temporary(dir.path(), cache.path());
    assert_eq!(search.status().unwrap().books, 0);
    assert!(
        search
            .search("anything", &Options::default())
            .unwrap()
            .books
            .is_empty()
    );
}

#[test]
fn nothing_is_indexed_while_it_is_off() {
    let mut f = Fixture::new();
    f.add("Quiet", &[&["a secret"]]);
    f.turn(false);
    let off = |e: parallax_search::Error| matches!(e, parallax_search::Error::Off);
    assert!(off(f.search().sync(|_, _| true).unwrap_err()));
    assert!(off(f
        .search()
        .search("secret", &Options::default())
        .unwrap_err()));
    let index = f.library.root().join("search.sqlite");
    assert!(!index.exists());
    let info = f.search().info().unwrap();
    assert_eq!(
        (
            info.enabled,
            info.books,
            info.index_bytes,
            info.estimate_bytes
        ),
        (false, 1, 0, parallax_search::BYTES_PER_BOOK)
    );

    f.turn(true);
    f.sync();
    assert!(f.search().info().unwrap().index_bytes > 0);

    f.turn(false);
    f.search().delete().unwrap();
    for suffix in ["", "-wal", "-shm"] {
        assert!(
            !f.library
                .root()
                .join(format!("search.sqlite{suffix}"))
                .exists()
        );
    }
    assert!(f.search().status().is_err());
    assert!(!index.exists(), "asking doesn't make it again");
}

#[test]
fn turning_it_off_part_way_stops_and_leaves_no_index() {
    let mut f = Fixture::new();
    for i in 0..3 {
        f.add(&format!("B{i}"), &[&["text"]]);
    }
    let search = f.search();
    let done = search
        .sync(|done, _| {
            if done == 1 {
                f.turn(false);
                search.delete().unwrap();
            }
            true
        })
        .unwrap();
    assert!(done.cancelled);
    assert!(!f.library.root().join("search.sqlite").exists());
}

#[test]
fn one_run_can_index_without_turning_it_on() {
    let mut f = Fixture::new();
    f.add("Quiet", &[&["a secret"]]);
    f.turn(false);
    let cache = tempfile::tempdir().unwrap();
    let search = Search::temporary(f.library.root(), cache.path());
    search.sync(|_, _| true).unwrap();
    let found = search.search("secret", &Options::default()).unwrap();
    assert_eq!(found.total_books, 1);
    assert!(!f.library.root().join("search.sqlite").exists());
}

#[test]
fn indexing_stops_while_disk_space_is_short() {
    let mut f = Fixture::new();
    f.add("One", &[&["alpha"]]);
    f.add("Two", &[&["beta"]]);
    let floor = parallax_search::SPACE_FLOOR;
    let done = f
        .search()
        .with_free_space(move |_| Ok(floor + 1))
        .sync(|_, _| true)
        .unwrap();
    let low = done.low_space.expect("short of the room two books need");
    assert_eq!(low.needed, floor + 2 * parallax_search::BYTES_PER_BOOK);
    assert_eq!((done.added, f.search().status().unwrap().pending()), (0, 2));
    let done = f
        .search()
        .with_free_space(|_| Ok(u64::MAX))
        .sync(|_, _| true)
        .unwrap();
    assert_eq!((done.added, done.low_space), (2, None));
}

#[test]
fn a_missing_file_is_unavailable_rather_than_waiting_for_ever() {
    let mut f = Fixture::new();
    let gone = f.add("Gone", &[&["alpha"]]);
    let file = f.library.book_file(gone);
    let kept = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    let status = f.search().status().unwrap();
    assert_eq!((status.unavailable, status.pending()), (1, 0));
    assert_eq!(f.sync().added, 0);
    fs::write(&file, kept).unwrap();
    assert_eq!(f.sync().added, 1);
}

#[test]
fn a_file_that_is_not_the_one_described_is_not_indexed() {
    let mut f = Fixture::new();
    let id = f.add("Mine", &[&["mine"]]);
    let other = f.dir.path().join("other.epub");
    epub(&other, "Other", &[&["somebody elses words"]]);
    let file = f.library.book_file(id);
    let mine = fs::read(&file).unwrap();
    fs::copy(&other, &file).unwrap();
    let done = f.sync();
    assert_eq!((done.added, done.unavailable), (0, 1));
    assert!(f.find("somebody").books.is_empty());
    assert_eq!(f.search().status().unwrap().pending(), 0);
    assert_eq!(f.sync().unavailable, 0, "left a while before another try");

    fs::write(&file, mine).unwrap();
    let again = f.search().with_retry_after(std::time::Duration::ZERO);
    assert_eq!(again.sync(|_, _| true).unwrap().added, 1);
}

#[test]
fn a_book_that_keeps_stopping_the_program_is_left_out() {
    let mut f = Fixture::new();
    f.add("Poison", &[&["alpha"]]);
    let crash = || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f.search().sync_guarded(
                || panic!("as if reading it brought the app down"),
                |_, _| true,
            )
        }))
    };
    for _ in 0..3 {
        assert!(crash().is_err());
    }
    let done = f.sync();
    assert_eq!((done.added, done.failed), (0, 1));
    assert_eq!(f.search().status().unwrap().pending(), 0);
}

#[test]
fn only_one_reads_books_at_a_time() {
    let mut f = Fixture::new();
    f.add("One", &[&["alpha"]]);
    let search = f.search();
    search
        .sync(|_, _| {
            let second = f.search().sync(|_, _| panic!("read it too")).unwrap();
            assert!(second.busy);
            true
        })
        .unwrap();
}

#[test]
fn a_book_added_during_a_pass_is_read_by_it() {
    let mut f = Fixture::new();
    f.add("One", &[&["alpha"]]);
    f.add("Two", &[&["beta"]]);
    let search = f.search().with_relist_after(std::time::Duration::ZERO);
    let root = f.library.root().to_path_buf();
    let mut late = true;
    let done = search
        .sync(|_, _| {
            if std::mem::take(&mut late) {
                let path = root.with_file_name("Late.epub");
                epub(&path, "Late", &[&["gamma"]]);
                Library::open(&root).unwrap().import(&path).unwrap();
            }
            true
        })
        .unwrap();
    assert_eq!(done.added, 3);
}

#[test]
fn removing_books_gives_the_space_back() {
    let mut f = Fixture::new();
    let text: String = (0..20_000).map(|i| format!("word{i} ")).collect();
    let big = f.add("Big", &[&[&text]]);
    f.add("Small", &[&["alpha"]]);
    f.sync();
    let index = f.library.root().join("search.sqlite");
    let full = fs::metadata(&index).unwrap().len();
    f.library.remove(big).unwrap();
    f.sync();
    let after = fs::metadata(&index).unwrap().len();
    assert!(after < full / 2, "{full} then {after}");
}

#[test]
fn a_newer_versions_index_is_left_alone() {
    let (f, ..) = library();
    let index = f.library.root().join("search.sqlite");
    let db = rusqlite::Connection::open(&index).unwrap();
    db.pragma_update(None, "user_version", 999).unwrap();
    drop(db);
    let newer = |e: parallax_search::Error| matches!(e, parallax_search::Error::Newer);
    assert!(newer(
        f.search()
            .search("lighthouse", &Options::default())
            .unwrap_err()
    ));
    assert!(newer(f.search().sync(|_, _| true).unwrap_err()));
    let db = rusqlite::Connection::open(&index).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 999);
}

#[test]
fn a_search_no_longer_wanted_stops() {
    let (f, ..) = library();
    let cancel = parallax_search::Cancel::default();
    cancel.cancel();
    let found = f
        .search()
        .search_with("lighthouse", &Options::default(), &cancel, || ());
    assert!(matches!(found, Err(parallax_search::Error::Cancelled)));
}

#[test]
fn too_many_matches_to_rank_are_still_counted_and_shown() {
    let mut f = Fixture::new();
    f.add("Once", &[&["tide"]]);
    f.add("Often", &[&["tide", "tide again", "and tide"]]);
    f.sync();
    let found = f
        .search()
        .with_rank_limit(2)
        .search("tide", &Options::default())
        .unwrap();
    assert_eq!(titles(&found), ["Often", "Once"]);
    assert_eq!(found.total_matches, 4);
    assert_eq!(found.books[0].passages[0].quote, "tide");
}

#[test]
fn a_book_is_only_read_for_results_while_guarded() {
    let (f, ..) = library();
    let held = std::cell::Cell::new(0);
    f.search()
        .search_with(
            "keeper",
            &Options::default(),
            &parallax_search::Cancel::default(),
            || held.set(held.get() + 1),
        )
        .unwrap();
    assert_eq!(held.get(), 2);
}
