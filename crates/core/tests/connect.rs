//! What happens when a Kobo connects and after a send: each part follows its
//! setting, and places are put back, read and matched in that order.

use std::fs;
use std::path::{Path, PathBuf};

use parallax_convert::Kepubify;
use parallax_core::kobo::catalog::remove_from_device;
use parallax_core::kobo::collections::{CollectionChange, apply};
use parallax_core::kobo::connect::{Done, Reconciled, reconcile};
use parallax_core::kobo::reading::PlacesSynced;
use parallax_core::kobo::send::{Filed, file_sent_books, send_library_books, update_on_device};
use parallax_core::kobo::upkeep::history;
use parallax_core::settings::{
    KOBO_LAYOUT, KOBO_LAYOUT_SIZE, KOBO_POSITIONS, KOBO_READER_SYNC, KOBO_RULES, KOBO_SERIES,
};
use parallax_core::transfer::SendOutcome;
use parallax_device_kobo::KoboDevice;
use parallax_library::{
    BookId, ImportOutcome, Library, NewReading, ReaderPosition, RuleDraft, RuleKind,
};
use parallax_types::{ContentId, ReadStatus};
use rusqlite::Connection;

const SERIAL: &str = "N000000000001";
const VERSION: &str =
    "N000000000001,4.1.15,4.38.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388";

struct Setup {
    _dir: tempfile::TempDir,
    library: Library,
    kobo: KoboDevice,
    backups: PathBuf,
    book: BookId,
}

impl Setup {
    /// A library with a book in a series, a rule for series, and a Kobo with
    /// a collection of the series' name.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KOBOeReader");
        fs::create_dir_all(mount.join(".kobo")).unwrap();
        fs::write(mount.join(".kobo/version"), VERSION).unwrap();
        Connection::open(mount.join(".kobo/KoboReader.sqlite"))
            .unwrap()
            .execute_batch(include_str!(
                "../../../tests/fixtures/kobo/schema-db174.sql"
            ))
            .unwrap();
        let kobo = KoboDevice::open(&mount).unwrap();
        let backups = dir.path().join("backups");
        let name = "Saga".to_owned();
        apply(&kobo, &backups, &[CollectionChange::Create { name }]).unwrap();

        let mut library = Library::open(dir.path().join("lib")).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
        let ImportOutcome::Added { book, .. } = library.import(&source).unwrap() else {
            panic!();
        };
        let mut edit = book.edit();
        edit.series = Some("Saga".into());
        library.update(book.id, &edit).unwrap();
        library
            .save_rule(
                None,
                &RuleDraft {
                    kind: RuleKind::Series,
                    enabled: true,
                    min_books: 1,
                    prefix: String::new(),
                },
            )
            .unwrap();
        Self {
            _dir: dir,
            library,
            kobo,
            backups,
            book: book.id,
        }
    }

    fn send(&mut self) -> Vec<SendOutcome> {
        let converter = Kepubify::locate().unwrap();
        let sent = send_library_books(
            &mut self.library,
            &self.kobo,
            &converter,
            &[self.book],
            |_| {},
        );
        assert!(sent[0].result.is_ok());
        sent
    }

    fn db(&self) -> Connection {
        Connection::open(self.kobo.db_path()).unwrap()
    }

    /// [`Self::new`], with something for every step of a connection to do.
    /// The book was 42% read on another Kobo, then sent here, where Nickel
    /// has just imported it, and was read last on the desktop, to 30%.
    fn connected() -> Self {
        let mut setup = Self::new();
        let content_id = setup.send()[0].result.as_ref().unwrap().content_id.clone();
        let (db, library) = (setup.db(), &setup.library);
        db.execute(
            "INSERT INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Accessibility, IsDownloaded, ReadStatus, ___PercentRead)
             VALUES (?1, 6, 'application/x-kobo-epub+zip', 'kepub_user', 'Parallax Test Book', -1, 'true', 0, 0)",
            [&content_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO Bookmark (BookmarkID, VolumeID, ContentID, StartContainerPath, StartContainerChildIndex, StartOffset,
                 EndContainerPath, EndContainerChildIndex, EndOffset, Text, Hidden, Type)
             VALUES ('b1', ?1, ?1, 'p', 0, 0, 'p', 0, 1, 'Quote', 'false', 'highlight')",
            [&content_id],
        )
        .unwrap();
        library
            .record_reading(
                setup.book,
                &NewReading {
                    device_serial: "N000000000002".into(),
                    status: ReadStatus::Reading,
                    percent: 42,
                    last_read: Some("2026-11-01T20:00:00+00:00".into()),
                    time_spent_secs: None,
                    chapter: Some("c2.xhtml#kobo.3.2".into()),
                },
            )
            .unwrap();
        library
            .set_reader_position_at(
                setup.book,
                &ReaderPosition {
                    href: "c1.xhtml".into(),
                    cfi: "epubcfi(/6/2!/4/6)".into(),
                    fraction: 0.3,
                    quote: Some("Kepubify wraps sentences in spans. That lets the Kobo".into()),
                },
                &"2026-11-02T09:00:00Z".into(),
            )
            .unwrap();
        library.set_setting(KOBO_LAYOUT.key, Some("on")).unwrap();
        library
            .set_setting(KOBO_LAYOUT_SIZE.key, Some("22"))
            .unwrap();
        setup
    }

    fn reconcile(&mut self) -> Reconciled {
        reconcile(&mut self.library, &self.kobo, &self.backups, |_| {}).unwrap()
    }

    /// Books in the collection named after the series.
    fn collected(&self) -> usize {
        let collections = self.kobo.open_db().unwrap().collections().unwrap();
        assert_eq!(collections.len(), 1, "rules never make one by themselves");
        collections[0].book_count
    }
}

/// Takes one step out of what was done.
type Clear = fn(&mut Reconciled);

fn everything() -> Reconciled {
    Reconciled {
        series: 1,
        grouped: 1,
        positions: 1,
        layout: 1,
        places: PlacesSynced {
            to_reader: 0,
            to_kobo: 1,
        },
        reading: 1,
        annotations: 1,
    }
}

#[test]
fn each_step_follows_its_setting() {
    assert_eq!(Setup::connected().reconcile(), everything());
    let switches: [(&str, Clear); 5] = [
        (KOBO_SERIES.key, |r| r.series = 0),
        (KOBO_RULES.key, |r| r.grouped = 0),
        (KOBO_POSITIONS.key, |r| r.positions = 0),
        (KOBO_LAYOUT.key, |r| r.layout = 0),
        (KOBO_READER_SYNC.key, |r| r.places = PlacesSynced::default()),
    ];
    for (key, clear) in switches {
        let mut setup = Setup::connected();
        setup.library.set_setting(key, Some("off")).unwrap();
        let mut expected = everything();
        clear(&mut expected);
        assert_eq!(setup.reconcile(), expected, "{key}");

        // And the Kobo itself was left alone.
        let shown = &setup.kobo.open_db().unwrap().books().unwrap()[0];
        assert_eq!(shown.series.is_none(), key == KOBO_SERIES.key, "{key}");
        assert_eq!(
            setup.collected(),
            usize::from(key != KOBO_RULES.key),
            "{key}"
        );
        let laid_out = setup.kobo.open_db().unwrap().books_with_layout().unwrap();
        assert_eq!(laid_out.is_empty(), key == KOBO_LAYOUT.key, "{key}");
        let percent = if key == KOBO_READER_SYNC.key { 42 } else { 30 };
        assert_eq!(shown.percent_read, percent, "{key}");
    }
}

/// Reading progress synced before the place is put back would record the new
/// copy as unread, and for good: the place would never be put back. Synced
/// after places are matched, it would record the desktop's place as the Kobo's.
#[test]
fn places_are_put_back_then_read_then_matched() {
    let mut setup = Setup::connected();
    let mut steps = Vec::new();
    let done = reconcile(&mut setup.library, &setup.kobo, &setup.backups, |step| {
        steps.push(step);
    })
    .unwrap();
    assert_eq!(done, everything());
    let recorded = setup
        .library
        .reading_on(setup.book, &SERIAL.into())
        .unwrap();
    let recorded = recorded.unwrap();
    assert_eq!(
        (recorded.status, recorded.percent),
        (ReadStatus::Reading, 42)
    );
    let shown = setup.kobo.open_db().unwrap().books().unwrap();
    assert_eq!(shown[0].percent_read, 30);
    assert_eq!(
        steps,
        [
            Done::Series(1),
            Done::Grouped(1),
            Done::Positions(1),
            Done::Layout(1),
            Done::Reading(1),
            Done::Places(done.places),
            Done::Annotations(1),
        ]
    );
}

#[test]
fn sent_books_are_filed_by_rules_unless_turned_off() {
    let mut setup = Setup::new();
    let sent = setup.send();
    let file = |setup: &mut Setup, collection| {
        let (library, kobo) = (&mut setup.library, &setup.kobo);
        file_sent_books(library, kobo, &setup.backups, &sent, collection).unwrap()
    };
    setup
        .library
        .set_setting(KOBO_RULES.key, Some("off"))
        .unwrap();
    assert_eq!(file(&mut setup, None), Filed::default());
    assert_eq!(setup.collected(), 0);

    setup.library.set_setting(KOBO_RULES.key, None).unwrap();
    let filed = file(&mut setup, Some("  "));
    assert_eq!((filed.collected, filed.grouped), (0, 1));
    assert_eq!(setup.collected(), 1);
}

#[test]
fn unplugging_after_a_send_only_matters_if_there_is_something_to_file() {
    let mut setup = Setup::new();
    let sent = setup.send();
    std::fs::remove_dir_all(setup.kobo.mount()).unwrap();
    let file = |setup: &mut Setup, collection| {
        let (library, kobo) = (&mut setup.library, &setup.kobo);
        file_sent_books(library, kobo, &setup.backups, &sent, collection)
    };
    let gone = |filed| matches!(filed, Err(parallax_device_kobo::Error::Disconnected));
    assert!(gone(file(&mut setup, None)), "there's a rule");

    setup
        .library
        .set_setting(KOBO_RULES.key, Some("off"))
        .unwrap();
    assert_eq!(file(&mut setup, None).unwrap(), Filed::default());
    assert!(gone(file(&mut setup, Some("Saga"))));

    // Nor if rules are on but there are none.
    setup.library.set_setting(KOBO_RULES.key, None).unwrap();
    for rule in setup.library.rules().unwrap() {
        setup.library.delete_rule(rule.id).unwrap();
    }
    assert_eq!(file(&mut setup, None).unwrap(), Filed::default());
}

#[test]
fn a_chosen_collection_is_used_whatever_the_rules_setting() {
    let mut setup = Setup::new();
    let sent = setup.send();
    setup
        .library
        .set_setting(KOBO_RULES.key, Some("off"))
        .unwrap();
    let (library, kobo) = (&mut setup.library, &setup.kobo);
    let filed = file_sent_books(library, kobo, &setup.backups, &sent, Some("Saga")).unwrap();
    assert_eq!((filed.collected, filed.grouped), (1, 0));
    assert_eq!(setup.collected(), 1);
}

#[test]
fn history_tells_changed_books_from_missing_ones() {
    let mut setup = Setup::new();
    let sent = setup.send();
    let sent = sent[0].result.as_ref().unwrap();
    let file = setup.kobo.mount().join(&sent.device_path);
    let all = history(&setup.kobo, usize::MAX);
    assert_eq!(all.state.books.len(), 1);
    assert!(all.changed.is_empty() && all.missing.is_empty());
    assert!(all.state.log.len() > 1);

    fs::write(&file, "something else").unwrap();
    let changed = history(&setup.kobo, 1);
    assert_eq!(changed.changed, std::slice::from_ref(&sent.content_id));
    assert_eq!(changed.state.log, all.state.log[..1]);
    let json = serde_json::to_value(&changed).unwrap();
    assert!(json["books"].is_array() && json["log"].is_array());
    assert_eq!(json["changed"][0], sent.content_id.as_str());

    fs::remove_file(&file).unwrap();
    assert_eq!(
        history(&setup.kobo, 1).missing,
        std::slice::from_ref(&sent.content_id)
    );
}

impl Setup {
    /// [`Self::new`], with the book changed at `modified_at`, which is ahead of
    /// the clock, as when the clock was set back after the edit. The desktop
    /// reader's place is left out, as it moves the Kobo's by itself.
    fn with_a_time_ahead(modified_at: &str) -> Self {
        let setup = Self::new();
        setup
            .library
            .set_setting(KOBO_READER_SYNC.key, Some("off"))
            .unwrap();
        let library =
            Connection::open(setup.backups.with_file_name("lib").join("library.sqlite")).unwrap();
        library
            .execute("UPDATE books SET modified_at = ?1", [modified_at])
            .unwrap();
        setup
    }

    /// Sends the book, which Nickel then imports as unopened.
    fn send_and_import(&mut self) -> ContentId {
        let content_id = self.send()[0].result.as_ref().unwrap().content_id.clone();
        self.db()
            .execute(
                "INSERT OR REPLACE INTO content (ContentID, ContentType, MimeType, ___UserID, Title, Accessibility, IsDownloaded, ReadStatus, ___PercentRead)
                 VALUES (?1, 6, 'application/x-kobo-epub+zip', 'kepub_user', 'Parallax Test Book', -1, 'true', 0, 0)",
                [&content_id],
            )
            .unwrap();
        content_id
    }

    fn read_to(&self, percent: u8, id: &ContentId) {
        self.db()
            .execute(
                "UPDATE content SET ReadStatus = 1, ___PercentRead = ?2, DateLastRead = '2026-11-01T20:00:00Z',
                     ChapterIDBookmarked = 'c2.xhtml#kobo.3.2' WHERE ContentID = ?1",
                rusqlite::params![id, percent],
            )
            .unwrap();
    }

    fn mark_unread(&self, id: &ContentId) {
        self.db()
            .execute(
                "UPDATE content SET ReadStatus = 0, ___PercentRead = 0, DateLastRead = NULL,
                     ChapterIDBookmarked = NULL WHERE ContentID = ?1",
                [id],
            )
            .unwrap();
    }

    fn percent(&self, id: &ContentId) -> i64 {
        self.db()
            .query_row(
                "SELECT ___PercentRead FROM content WHERE ContentID = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    }
}

/// Times ahead of the clock, to the millisecond and, as older versions wrote
/// them, to the second.
const AHEAD: [&str; 2] = ["2999-01-01T00:00:00.000Z", "2999-01-01T00:00:00Z"];

#[test]
fn a_book_marked_unread_stays_so_when_its_time_is_ahead_of_the_clock() {
    for ahead in AHEAD {
        let mut setup = Setup::with_a_time_ahead(ahead);
        let id = setup.send_and_import();
        setup.read_to(50, &id);
        setup.reconcile();
        setup.mark_unread(&id);
        for connection in [2, 3] {
            assert_eq!(setup.reconcile().positions, 0, "{ahead} {connection}");
            assert_eq!(setup.percent(&id), 0, "{ahead} {connection}");
        }
    }
}

#[test]
fn a_book_sent_again_gets_its_place_back_when_its_time_is_ahead_of_the_clock() {
    for ahead in AHEAD {
        let mut setup = Setup::with_a_time_ahead(ahead);
        let id = setup.send_and_import();
        setup.read_to(50, &id);
        setup.reconcile();
        // Taken off the Kobo and sent again, before the clock has caught up.
        let removed = remove_from_device(
            Some(&mut setup.library),
            &setup.kobo,
            &setup.backups,
            std::slice::from_ref(&id),
        )
        .unwrap();
        assert!(removed[0].result.is_ok());
        let id = setup.send_and_import();
        assert_eq!(setup.reconcile().positions, 1, "{ahead}");
        assert_eq!(setup.percent(&id), 50, "{ahead}");
        // And what the Kobo then reports counts as usual.
        setup.read_to(70, &id);
        setup.reconcile();
        setup.mark_unread(&id);
        assert_eq!(setup.reconcile().positions, 0, "{ahead}");
        assert_eq!(setup.percent(&id), 0, "{ahead}");
    }
}

impl Setup {
    /// [`Self::new`], or [`Self::with_a_time_ahead`] given one. The desktop
    /// reader's place is left out of both.
    fn reading_only(ahead: Option<&str>) -> Self {
        if let Some(ahead) = ahead {
            return Self::with_a_time_ahead(ahead);
        }
        let setup = Self::new();
        setup
            .library
            .set_setting(KOBO_READER_SYNC.key, Some("off"))
            .unwrap();
        setup
    }

    /// A book sent, read to 50% and reported.
    fn reported(ahead: Option<&str>) -> (Self, ContentId) {
        let mut setup = Self::reading_only(ahead);
        let id = setup.send_and_import();
        setup.read_to(50, &id);
        setup.reconcile();
        (setup, id)
    }

    /// Replaces the copy on the Kobo, which keeps its reading state.
    fn update(&mut self) {
        a_second_passes();
        let converter = Kepubify::locate().unwrap();
        let updated = update_on_device(
            &mut self.library,
            &self.kobo,
            &converter,
            &self.backups,
            &[self.book],
            |_| {},
        )
        .unwrap();
        assert!(updated[0].result.is_ok());
    }

    /// Takes the book off the Kobo, some time after what came before.
    fn remove(&mut self, id: &ContentId) {
        a_second_passes();
        let removed = remove_from_device(
            Some(&mut self.library),
            &self.kobo,
            &self.backups,
            std::slice::from_ref(id),
        )
        .unwrap();
        assert!(removed[0].result.is_ok());
    }

    /// Marks the book unread on the Kobo, which two connections leave be.
    fn stays_unread(&mut self, id: &ContentId, case: &str) {
        self.mark_unread(id);
        for connection in 1..=2 {
            assert_eq!(self.reconcile().positions, 0, "{case} {connection}");
            assert_eq!(self.percent(id), 0, "{case} {connection}");
        }
    }

    /// The saved reports, and when the one from this Kobo was seen.
    fn reports(&self) -> (i64, String) {
        Connection::open(self.backups.with_file_name("lib").join("library.sqlite"))
            .unwrap()
            .query_row(
                "SELECT count(*), max(seen_at) FROM reading WHERE device_serial = ?1",
                [SERIAL],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    }
}

/// Reports are timed to the second, and one in the second a copy was sent
/// counts as coming after it.
fn a_second_passes() {
    std::thread::sleep(std::time::Duration::from_secs(1));
}

/// A correct clock, and [`AHEAD`] of it.
const CLOCKS: [Option<&str>; 3] = [None, Some(AHEAD[0]), Some(AHEAD[1])];

#[test]
fn a_book_marked_unread_after_an_update_stays_unread() {
    for clock in CLOCKS {
        let (mut setup, id) = Setup::reported(clock);
        setup.update();
        // The Kobo reports just what it did before.
        setup.reconcile();
        setup.stays_unread(&id, &format!("{clock:?}"));
    }
}

#[test]
fn a_book_marked_unread_after_being_sent_again_stays_unread() {
    for clock in CLOCKS {
        let (mut setup, id) = Setup::reported(clock);
        setup.remove(&id);
        let id = setup.send_and_import();
        assert_eq!(setup.reconcile().positions, 1, "{clock:?}");
        assert_eq!(setup.percent(&id), 50, "{clock:?}");
        setup.stays_unread(&id, &format!("{clock:?}"));
    }
}

#[test]
fn a_book_sent_again_twice_between_connections_gets_its_place_back_once() {
    for clock in CLOCKS {
        let (mut setup, id) = Setup::reported(clock);
        setup.update();
        setup.reconcile();
        setup.remove(&id);
        let id = setup.send_and_import();
        setup.remove(&id);
        let id = setup.send_and_import();
        assert_eq!(setup.reconcile().positions, 1, "{clock:?}");
        assert_eq!(setup.percent(&id), 50, "{clock:?}");
        assert_eq!(setup.reconcile().positions, 0, "{clock:?}");
        setup.stays_unread(&id, &format!("{clock:?}"));
    }
}

#[test]
fn a_report_is_saved_again_only_once_after_a_send() {
    for clock in CLOCKS {
        let (mut setup, _) = Setup::reported(clock);
        setup.update();
        assert_eq!(setup.reconcile().reading, 1, "{clock:?}");
        // A time no later save would write, to tell whether there is one.
        Connection::open(setup.backups.with_file_name("lib").join("library.sqlite"))
            .unwrap()
            .execute("UPDATE reading SET seen_at = '9999-01-01T00:00:00Z'", [])
            .unwrap();
        for connection in 1..=2 {
            assert_eq!(setup.reconcile().reading, 0, "{clock:?} {connection}");
        }
        assert_eq!(
            setup.reports(),
            (1, "9999-01-01T00:00:00Z".into()),
            "{clock:?}"
        );
    }
}
