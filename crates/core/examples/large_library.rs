//! Times the library on synthetic collections: `just bench-library`.
//!
//! Each size gets a temporary library, never yours: rows are written straight
//! into its database (importing 25,000 files would mostly time the importer),
//! with a small real EPUB and cover per book so checks have files to read.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

use parallax_library::Library;
use rusqlite::{Connection, params};
use zip::write::SimpleFileOptions;

const DEFAULT_SIZES: [usize; 3] = [1_000, 10_000, 25_000];

const ADJECTIVES: [&str; 20] = [
    "Silent",
    "Crimson",
    "Lost",
    "Winter",
    "Hidden",
    "Broken",
    "Golden",
    "Last",
    "Pale",
    "Northern",
    "Burning",
    "Quiet",
    "Hollow",
    "Distant",
    "Iron",
    "Glass",
    "Salt",
    "Amber",
    "Forgotten",
    "Second",
];
const NOUNS: [&str; 20] = [
    "Harbor", "Orchard", "Crown", "River", "Archive", "Garden", "Signal", "Tower", "Map", "Season",
    "Letters", "Road", "Empire", "Lantern", "Coast", "Library", "Machine", "Sister", "Kingdom",
    "Atlas",
];
const FIRST: [&str; 16] = [
    "Ada", "Brandon", "Clara", "Dennis", "Elena", "Frank", "Grace", "Hugo", "Iris", "Jonas",
    "Kira", "Liam", "Maya", "Nils", "Olga", "Pavel",
];
const LAST: [&str; 25] = [
    "Abbott",
    "Barrow",
    "Calder",
    "Delacroix",
    "Eriksen",
    "Farrow",
    "Garnet",
    "Hollis",
    "Ibarra",
    "Jansen",
    "Kovac",
    "Lindqvist",
    "Marlow",
    "Nakamura",
    "Okafor",
    "Pryce",
    "Quill",
    "Rosenthal",
    "Sato",
    "Thorne",
    "Underwood",
    "Vance",
    "Whitlock",
    "Yardley",
    "Zielinski",
];
const TAGS: [&str; 16] = [
    "Fantasy",
    "Science Fiction",
    "Mystery & Thriller",
    "Romance",
    "Classics",
    "History",
    "Poetry",
    "Horror",
    "Humor",
    "Nonfiction",
    "sci-fi",
    "favourites",
    "to-reread",
    "signed",
    "book-club",
    "Literary Fiction",
];

/// A small repeatable generator, so every run builds the same library.
struct Rng(u64);
impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % below as u64).unwrap_or(0)
    }
}

fn cover(seed: usize) -> Vec<u8> {
    let img = image::RgbImage::from_fn(400, 600, |x, y| {
        let s = u32::try_from(seed).unwrap_or(0);
        #[expect(clippy::cast_possible_truncation, reason = "reduced modulo 256")]
        image::Rgb([
            ((s * 53 + x / 8) % 256) as u8,
            ((s * 101 + y / 8) % 256) as u8,
            ((s * 197) % 256) as u8,
        ])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn epub(cover: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut chapter = String::from(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body>"#,
    );
    for i in 0..40 {
        let _ = write!(
            chapter,
            "<p>Paragraph {i} of a synthetic chapter about nothing.</p>"
        );
    }
    chapter.push_str("</body></html>");
    for (name, data) in [
        ("mimetype", b"application/epub+zip".to_vec()),
        ("META-INF/container.xml", br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_vec()),
        ("content.opf", br#"<?xml version="1.0"?><package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">synthetic</dc:identifier><dc:title>Synthetic</dc:title><dc:language>en</dc:language></metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/><item id="cover" href="cover.jpg" media-type="image/jpeg" properties="cover-image"/><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/></manifest><spine><itemref idref="c"/></spine></package>"#.to_vec()),
        ("nav.xhtml", br#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol><li><a href="c.xhtml">One</a></li></ol></nav></body></html>"#.to_vec()),
        ("c.xhtml", chapter.into_bytes()),
        ("cover.jpg", cover.to_vec()),
    ] {
        zip.start_file(name, stored).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn generate(root: &Path, count: usize) {
    drop(Library::open(root).unwrap());
    let covers: Vec<Vec<u8>> = (0..24).map(cover).collect();
    let epubs: Vec<Vec<u8>> = covers.iter().map(|c| epub(c)).collect();
    let conn = Connection::open(root.join("library.sqlite")).unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let authors = (count / 6).max(20);
    for id in 1..=count {
        let author = rng.next(authors);
        let name = format!(
            "{} {}{}",
            FIRST[author % FIRST.len()],
            LAST[author % LAST.len()],
            if author >= FIRST.len() * LAST.len() {
                format!(" {}", author / 400)
            } else {
                String::new()
            },
        );
        let series = (rng.next(10) < 4).then(|| {
            format!(
                "The {} {}",
                ADJECTIVES[author % 20],
                NOUNS[(author / 3) % 20]
            )
        });
        // One book in fifty shares a title and author with another, for duplicates.
        let number = if id % 50 == 0 { id - 1 } else { id };
        let title = format!(
            "{}{} {} {}",
            if number % 3 == 0 { "The " } else { "" },
            ADJECTIVES[number % 20],
            NOUNS[(number / 20) % 20],
            number
        );
        let tags: Vec<&str> = (0..rng.next(4))
            .map(|_| TAGS[rng.next(TAGS.len())])
            .collect();
        let description = format!(
            "<p>{}</p>",
            "A long journey across the coast, told by the people who stayed behind. "
                .repeat(4 + rng.next(8))
        );
        let has_cover = rng.next(20) != 0;
        let added = format!(
            "20{:02}-{:02}-{:02}T10:00:00Z",
            20 + id % 6,
            1 + id % 12,
            1 + id % 28
        );
        tx.execute(
            "INSERT INTO books (id, title, authors, series, series_index, tags, language, publisher, description,
                 identifiers, file_hash, file_size, original_name, has_cover, added_at, modified_at,
                 contributors, published, words, pages, pages_estimated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'en', 'Synthetic Press', ?7, ?8, ?9, 500000, ?10, ?11, ?12, ?12, '[]', ?13, ?14, ?15, 1)",
            params![
                id,
                title,
                serde_json::to_string(&[&name]).unwrap(),
                series,
                series.as_ref().map(|_| (1 + rng.next(9)).to_string()),
                serde_json::to_string(&tags).unwrap(),
                description,
                format!(r#"[{{"scheme":"isbn","value":"978{id:010}"}}]"#),
                format!("{id:064}"),
                format!("{title}.epub"),
                has_cover,
                added,
                format!("{}-01-01", 1900 + rng.next(120)),
                40_000 + rng.next(200_000),
                100 + rng.next(700),
            ],
        )
        .unwrap();
        if rng.next(10) < 3 {
            let (status, percent) = match rng.next(3) {
                0 => ("finished", 100),
                1 => ("reading", 1 + rng.next(98)),
                _ => ("unread", 0),
            };
            tx.execute(
                "INSERT INTO reading VALUES (?1, 'N000000000001', ?2, ?3, ?4, 600, ?4, NULL)",
                params![id, status, percent, added],
            )
            .unwrap();
        }
        if rng.next(20) == 0 {
            for n in 0..3 {
                tx.execute(
                    "INSERT INTO annotations (device_serial, bookmark_id, book_id, kind, text, position)
                     VALUES ('N000000000001', ?1, ?2, 'highlight', 'A line worth keeping', 0.5)",
                    params![format!("{id}-{n}"), id],
                )
                .unwrap();
            }
        }
        if rng.next(10) == 0 {
            tx.execute(
                "INSERT INTO device_copies (book_id, device_serial, device_path, content_id, sent_at)
                 VALUES (?1, 'N000000000001', ?2, ?2, ?3)",
                params![id, format!("books/{id}.kepub.epub"), added],
            )
            .unwrap();
        }
        let dir = root.join("books").join(id.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("book.epub"), &epubs[id % epubs.len()]).unwrap();
        if has_cover {
            fs::write(dir.join("cover.jpg"), &covers[id % covers.len()]).unwrap();
        }
    }
    tx.commit().unwrap();

    // A saved Goodreads export covering a quarter of the books.
    let mut csv =
        String::from("Book Id,Title,Author,ISBN13,My Rating,Exclusive Shelf,Date Added\n");
    let mut stmt = conn
        .prepare("SELECT id, title, json_extract(authors, '$[0]') FROM books WHERE id % 4 = 0")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .unwrap();
    for row in rows {
        let (id, title, author) = row.unwrap();
        let _ = writeln!(csv, "{id},{title},{author},978{id:010},4,read,2024/05/01");
    }
    let file = root.join("goodreads.csv");
    fs::write(&file, csv).unwrap();
    let mut library = Library::open(root).unwrap();
    parallax_core::goodreads::import_file(
        &mut library,
        &file,
        &parallax_core::goodreads::Resolutions::default(),
    )
    .unwrap();
}

fn time<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = work();
    println!(
        "  {name:<44} {:>10.1} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    out
}

fn bench(root: &Path, count: usize) {
    // Warm the file cache so runs compare like with like.
    drop(Library::open(root).unwrap().books().unwrap());
    let mut library = time("Library::open", || Library::open(root).unwrap());
    let books = time("books()", || library.books().unwrap());
    assert_eq!(books.len(), count);
    let rows = time("library_list (books, covers, reading, notes)", || {
        library
            .listed(library.books().unwrap())
            .unwrap()
            .into_iter()
            .map(|b| (b.book, b.cover, b.reading, b.annotations))
            .collect::<Vec<_>>()
    });
    // The JSON values the payload is made from, timed apart from the listing.
    let listed = time("library_list rows as JSON values", || {
        rows.into_iter()
            .map(|(book, cover, reading, annotations)| {
                serde_json::json!({ "book": book, "cover": cover, "reading": reading, "annotations": annotations })
            })
            .collect::<Vec<_>>()
    });
    let json = time("serialise the library_list payload", || {
        serde_json::to_string(&listed).unwrap()
    });
    println!(
        "  {:<44} {:>10.1} MB",
        "library_list payload size",
        json.len() as f64 / 1e6
    );
    time("goodreads_matches", || {
        let saved = parallax_core::goodreads::saved(&library).unwrap();
        parallax_core::goodreads::library_matches(&saved, &library.books().unwrap())
    });
    time("goodreads_insights", || {
        parallax_core::goodreads_insights::insights(
            &library,
            parallax_core::goodreads_insights::today(),
        )
        .unwrap()
    });
    time("books_on_any_device", || {
        library.books_on_any_device().unwrap()
    });
    time("find duplicates", || {
        parallax_core::duplicates::library_duplicates(&library).unwrap()
    });
    time("check library (reads every file)", || {
        parallax_core::health::check_library(&library, |_, _| {}).unwrap()
    });
    time("series gaps (comparison part of the check)", || {
        parallax_core::health::series_gaps(&books)
    });
    time("tidy genres plan", || {
        parallax_core::genres::plan(&library, None).unwrap()
    });
    let meta = parallax_epub::Metadata {
        title: Some("Nothing Like Any Other".into()),
        authors: vec!["No One".into()],
        ..Default::default()
    };
    time("100 duplicate lookups (one per imported file)", || {
        for _ in 0..100 {
            library.find_similar_to(&meta).unwrap();
        }
    });
    let ids: Vec<i64> = (1..=1_000.min(count))
        .map(|i| i64::try_from(i).unwrap())
        .collect();
    time("retag 1,000 books (tidy genres)", || {
        for &id in &ids {
            library.retag(id, &["Fantasy".to_owned()]).unwrap();
        }
    });
    time("edit 1,000 books (one command each)", || {
        for &id in &ids {
            let edit = library.book(id).unwrap().edit();
            library.update(id, &edit).unwrap();
        }
    });
}

fn main() {
    let sizes: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("sizes are numbers of books"))
        .collect();
    let sizes = if sizes.is_empty() {
        DEFAULT_SIZES.to_vec()
    } else {
        sizes
    };
    for count in sizes {
        let dir = tempfile::tempdir().unwrap();
        println!("{count} books");
        time("(generate the synthetic library)", || {
            generate(dir.path(), count);
        });
        bench(dir.path(), count);
    }
}
