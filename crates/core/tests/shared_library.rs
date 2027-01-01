//! Long work on a library that others are using. Each slow step is a converter
//! or progress report that stops until the test lets it go on, so nothing here
//! depends on timing. Work that held the library would never get there, which
//! [`finishes`] turns into a failure.

use std::collections::BTreeMap;
use std::fs;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use parallax_convert::Converter;
use parallax_convert::amazon::EpubToAzw3;
use parallax_core::export::{
    BookFormat, DEFAULT_TEMPLATE, Destination, ExportOptions, export_books,
};
use parallax_core::ingest::import_file;
use parallax_core::kindle::{self, SendOptions};
use parallax_core::kobo::catalog::books_on_device;
use parallax_core::kobo::send::{send_library_books, update_on_device};
use parallax_core::transfer::{Progress, SendOutcome};
use parallax_device_kindle::KindleDevice;
use parallax_device_kindle::storage::DriveStorage;
use parallax_device_kobo::KoboDevice;
use parallax_epub::Epub;
use parallax_library::{BookId, Error, ImportOutcome, Library, LibraryHandle, SnapshotOp};

const SERIAL: &str = "N000000000001";
const VERSION: &str =
    "N000000000001,4.1.15,4.38.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388";

/// The library as the app shares it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Library>>);

impl LibraryHandle for Shared {
    fn with<T>(&mut self, step: impl FnOnce(&mut Library) -> T) -> T {
        step(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Runs a test that would hang if something kept the library to itself.
fn finishes(test: impl FnOnce() + Send + 'static) {
    case_finishes("the test", test);
}

/// [`finishes`] for one case of several, each with a minute of its own.
fn case_finishes(case: &str, test: impl FnOnce() + Send + 'static) {
    let (done, is_done) = channel();
    let running = thread::spawn(move || {
        test();
        let _ = done.send(());
    });
    match is_done.recv_timeout(Duration::from_mins(1)) {
        Err(RecvTimeoutError::Timeout) => panic!("{case} is still waiting after a minute"),
        // Finished, or panicked and says why.
        _ => running.join().unwrap_or_else(|panic| resume_unwind(panic)),
    }
}

/// Somewhere work stops until it's told to go on.
struct Gate {
    reached: Sender<()>,
    go_on: Mutex<Receiver<()>>,
}

/// The test's side of a [`Gate`].
struct Hold {
    reached: Receiver<()>,
    go_on: Sender<()>,
}

fn gate() -> (Gate, Hold) {
    let (reached, was_reached) = channel();
    let (go_on, may_go_on) = channel();
    let gate = Gate {
        reached,
        go_on: Mutex::new(may_go_on),
    };
    let hold = Hold {
        reached: was_reached,
        go_on,
    };
    (gate, hold)
}

impl Gate {
    fn wait(&self) {
        self.reached.send(()).unwrap();
        self.go_on.lock().unwrap().recv().unwrap();
    }
}

/// A converter that takes as long as the test likes.
struct Slow(Gate);

impl Converter for Slow {
    fn convert(&self, input: &Path, output: &Path) -> parallax_convert::Result<()> {
        self.0.wait();
        fs::copy(input, output).unwrap();
        Ok(())
    }
}

/// A slow converter that makes the same EPUB of anything.
struct ToEpub(Gate, PathBuf);
impl Converter for ToEpub {
    fn convert(&self, _: &Path, output: &Path) -> parallax_convert::Result<()> {
        self.0.wait();
        fs::copy(&self.1, output).unwrap();
        Ok(())
    }
}

struct Instant;

impl Converter for Instant {
    fn convert(&self, input: &Path, output: &Path) -> parallax_convert::Result<()> {
        fs::copy(input, output).unwrap();
        Ok(())
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/epub")
        .join(name)
}

struct Setup {
    dir: tempfile::TempDir,
    library: Shared,
    kobo: KoboDevice,
    id: BookId,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KOBOeReader");
        fs::create_dir_all(mount.join(".kobo")).unwrap();
        fs::write(mount.join(".kobo/version"), VERSION).unwrap();
        rusqlite::Connection::open(mount.join(".kobo/KoboReader.sqlite"))
            .unwrap()
            // In one transaction, as waiting for the disk after each of its 51
            // statements took most of these tests' time on Windows.
            .execute_batch(concat!(
                "BEGIN;",
                include_str!("../../../tests/fixtures/kobo/schema-db174.sql"),
                "COMMIT;"
            ))
            .unwrap();
        let mut library = Library::open(dir.path().join("library")).unwrap();
        let id = added(library.import(&fixture("minimal.epub")).unwrap());
        Self {
            library: Shared(Arc::new(Mutex::new(library))),
            kobo: KoboDevice::open(&mount).unwrap(),
            id,
            dir,
        }
    }

    fn send(
        &self,
        converter: &dyn Converter,
        on_progress: impl FnMut(Progress),
    ) -> Vec<SendOutcome> {
        let mut library = self.library.clone();
        send_library_books(&mut library, &self.kobo, converter, &[self.id], on_progress)
    }

    fn library<T>(&self, step: impl FnOnce(&mut Library) -> T) -> T {
        self.library.clone().with(step)
    }

    fn copies(&self) -> usize {
        self.library(|l| l.device_copies(&SERIAL.into()).unwrap().len())
    }
}

fn added(outcome: ImportOutcome) -> BookId {
    match outcome {
        ImportOutcome::Added { book, .. } => book.id,
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("not added: {other:?}"),
    }
}

fn retitle(library: &mut Library, id: BookId, title: &str) {
    let mut edit = library.book(id).unwrap().edit();
    edit.title = title.into();
    library.update(id, &edit).unwrap();
}

#[test]
fn a_book_edited_while_it_is_sent_is_out_of_date_on_the_kobo() {
    finishes(|| {
        let setup = Setup::new();
        let (gate, hold) = gate();
        let sent = thread::scope(|s| {
            let sending = s.spawn(|| setup.send(&Slow(gate), |_| {}));
            hold.reached.recv().unwrap();
            // Half way through, the library can be read and changed.
            setup.library(|library| retitle(library, setup.id, "Changed meanwhile"));
            hold.go_on.send(()).unwrap();
            sending.join().unwrap()
        });
        let sent = sent[0].result.as_ref().unwrap();
        let copy = Epub::open(setup.kobo.mount().join(&sent.device_path)).unwrap();
        assert_ne!(copy.metadata().title.as_deref(), Some("Changed meanwhile"));
        let on_kobo = books_on_device(&mut setup.library.clone(), &setup.kobo).unwrap();
        assert!(on_kobo[0].stale);
    });
}

#[test]
fn a_book_stays_until_its_copy_is_made_and_can_go_while_that_is_sent() {
    finishes(|| {
        let setup = Setup::new();
        let (convert, converting) = gate();
        let (copy, copying) = gate();
        let sent = thread::scope(|s| {
            let sending = s.spawn(|| {
                let mut copy = Some(copy);
                setup.send(&Slow(convert), |event| {
                    if matches!(event, Progress::Copying { .. })
                        && let Some(copy) = copy.take()
                    {
                        copy.wait();
                    }
                })
            });
            converting.reached.recv().unwrap();
            let removed = setup.library(|library| library.remove(setup.id));
            assert!(matches!(removed, Err(Error::InUse(_))));
            converting.go_on.send(()).unwrap();

            copying.reached.recv().unwrap();
            setup.library(|library| library.remove(setup.id)).unwrap();
            copying.go_on.send(()).unwrap();
            sending.join().unwrap()
        });
        let sent = sent[0].result.as_ref().unwrap();
        // Whole on the Kobo, as if the book had been removed after it was sent.
        Epub::open(setup.kobo.mount().join(&sent.device_path)).unwrap();
        assert_eq!(setup.copies(), 0);
    });
}

#[test]
fn a_book_removed_before_its_turn_is_reported_and_not_sent() {
    finishes(|| {
        let setup = Setup::new();
        setup.library(|library| library.remove(setup.id)).unwrap();
        let sent = setup.send(&Instant, |_| {});
        assert!(sent[0].result.is_err());
        assert_eq!(setup.copies(), 0);
    });
}

#[test]
fn an_export_lets_go_of_the_library_while_it_converts() {
    finishes(|| {
        let setup = Setup::new();
        let (gate, hold) = gate();
        let to = setup.dir.path().join("exported");
        let options = ExportOptions {
            template: DEFAULT_TEMPLATE.to_owned(),
            format: BookFormat::Kepub,
            settings: None,
        };
        let exported = thread::scope(|s| {
            let exporting = s.spawn(|| {
                // The converter has to be shareable, as books convert side by side.
                let slow = Slow(gate);
                let mut library = setup.library.clone();
                export_books(
                    &mut library,
                    &[setup.id],
                    &options,
                    &Destination::Folder(to.clone()),
                    Some(&slow),
                    |_, _| {},
                )
            });
            hold.reached.recv().unwrap();
            // The export has its own copy by now, so the book can even go.
            setup.library(|library| library.remove(setup.id)).unwrap();
            hold.go_on.send(()).unwrap();
            exporting.join().unwrap().unwrap()
        });
        let file = exported[0].result.as_ref().unwrap();
        Epub::open(file).unwrap();
    });
}

#[test]
fn an_amazon_book_converts_without_the_library_and_is_added_once() {
    finishes(|| {
        let setup = Setup::new();
        let amazon = fixture("../amazon/book.azw3");
        let import = |gate| {
            let mut library = setup.library.clone();
            let converter = ToEpub(gate, fixture("minimal.epub"));
            import_file(&mut library, &converter, &amazon).unwrap()
        };
        let ((first, first_hold), (second, second_hold)) = (gate(), gate());
        let (one, two) = thread::scope(|s| {
            let one = s.spawn(|| import(first));
            let two = s.spawn(|| import(second));
            // Both looked for the book and are converting it.
            first_hold.reached.recv().unwrap();
            second_hold.reached.recv().unwrap();
            assert_eq!(setup.library(|library| library.books().unwrap().len()), 1);
            first_hold.go_on.send(()).unwrap();
            second_hold.go_on.send(()).unwrap();
            (one.join().unwrap(), two.join().unwrap())
        });
        let is_new = |outcome: &ImportOutcome| matches!(outcome, ImportOutcome::Added { .. });
        assert_ne!(is_new(&one), is_new(&two));
        assert_eq!(setup.library(|library| library.books().unwrap().len()), 2);
    });
}

/// Work that takes several books, one after another.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Job {
    KoboSend,
    KoboUpdate,
    KindleSend,
    KindleUpdate,
    Export,
}

/// What happens to the second book while the first is converted.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meanwhile {
    /// It's removed and another is added.
    Replaced,
    /// The same by an older version, which gives the new book its id.
    ReplacedElsewhere,
    /// Someone tries to go back to a library where its id was another book's.
    Restored,
    /// Both are edited.
    Edited,
}

/// Two books, on both devices, and the files they came from and one more.
struct Two {
    setup: Setup,
    kindle: KindleDevice,
    kindle_root: PathBuf,
    third: PathBuf,
    second: BookId,
    snapshot: String,
}

/// Converts for whichever device, after waiting at the gate if there is one.
struct ConvertFor(Job, Option<Gate>);

impl Converter for ConvertFor {
    fn convert(&self, input: &Path, output: &Path) -> parallax_convert::Result<()> {
        if let Some(gate) = &self.1 {
            gate.wait();
        }
        match self.0 {
            Job::KindleSend | Job::KindleUpdate => EpubToAzw3.convert(input, output),
            _ => Instant.convert(input, output),
        }
    }
}

/// Where a job stops once the first book has been read and the second hasn't.
enum Stop {
    /// While the first is converted, or for an export before it is.
    Converting(Gate),
    /// While the first is copied to the device. Nothing reads its file by then.
    Copying(Gate),
}

impl Two {
    fn new(job: Job) -> Self {
        let setup = Setup::new();
        let kindle_root = setup.dir.path().join("Kindle");
        fs::create_dir_all(kindle_root.join("documents")).unwrap();
        fs::create_dir_all(kindle_root.join("system/thumbnails")).unwrap();
        let kindle = KindleDevice::new(
            Arc::new(DriveStorage::new(&kindle_root)),
            kindle_root.as_path().into(),
            "G0033W0000000001".into(),
            String::new(),
            None,
        );
        let titled = |title: &str| {
            let mut scratch = Library::open(setup.dir.path().join("scratch")).unwrap();
            scratch.import(&fixture("minimal.epub")).unwrap();
            let id = scratch.books().unwrap()[0].id;
            retitle(&mut scratch, id, title);
            let out = setup.dir.path().join(format!("{title}.epub"));
            scratch.source(id).unwrap().export(&out, None).unwrap();
            out
        };
        let (second, third) = (titled("Second"), titled("Third"));
        let (second, snapshot) = setup.library(|library| {
            let snapshot = library.snapshot(SnapshotOp::Tidy, None).unwrap();
            let snapshot = snapshot.file_name().unwrap().to_string_lossy().into_owned();
            (added(library.import(&second).unwrap()), snapshot)
        });
        let two = Self {
            setup,
            kindle,
            kindle_root,
            third,
            second,
            snapshot,
        };
        let earlier = match job {
            Job::KoboUpdate => Some(Job::KoboSend),
            Job::KindleUpdate => Some(Job::KindleSend),
            _ => None,
        };
        if let Some(send) = earlier {
            for result in two.run(send, None) {
                result.unwrap();
            }
        }
        two
    }

    /// Does the job and says how each book went, and where it is.
    fn run(&self, job: Job, stop: Option<Stop>) -> Vec<Result<PathBuf, String>> {
        // An export reads several books before it converts any.
        let (mut reading, converting, mut copying) = match stop {
            Some(Stop::Converting(gate)) if job == Job::Export => (Some(gate), None, None),
            Some(Stop::Converting(gate)) => (None, Some(gate), None),
            Some(Stop::Copying(gate)) => (None, None, Some(gate)),
            None => (None, None, None),
        };
        let report = |progress| {
            if matches!(progress, Progress::Copying { .. })
                && let Some(gate) = copying.take()
            {
                gate.wait();
            }
        };
        let converter = &ConvertFor(job, converting);
        let mut library = self.setup.library.clone();
        let ids = [self.setup.id, self.second];
        let options = SendOptions {
            converter,
            page_numbers: false,
        };
        let kobo = &self.setup.kobo;
        let (outcomes, root) = match job {
            Job::KoboSend => (
                send_library_books(&mut library, kobo, converter, &ids, report),
                kobo.mount(),
            ),
            Job::KoboUpdate => {
                let backups = self.setup.dir.path().join("backups");
                let updated =
                    update_on_device(&mut library, kobo, converter, &backups, &ids, report);
                (updated.unwrap(), kobo.mount())
            }
            Job::KindleSend => (
                kindle::send_library_books(&mut library, &self.kindle, &options, &ids, report),
                self.kindle_root.as_path(),
            ),
            Job::KindleUpdate => (
                kindle::update_on_device(&mut library, &self.kindle, &options, &ids, report),
                self.kindle_root.as_path(),
            ),
            Job::Export => {
                let options = ExportOptions {
                    template: DEFAULT_TEMPLATE.to_owned(),
                    format: BookFormat::Kepub,
                    settings: None,
                };
                let to = Destination::Folder(self.setup.dir.path().join("exported"));
                let exported = export_books(
                    &mut library,
                    &ids,
                    &options,
                    &to,
                    Some(converter),
                    |_, _| {
                        if let Some(gate) = reading.take() {
                            gate.wait();
                        }
                    },
                );
                let mut exported = exported.unwrap();
                // Failures come before the rest of their batch.
                exported.sort_by_key(|e| e.book_id != self.setup.id);
                return exported
                    .into_iter()
                    .map(|e| e.result.map(PathBuf::from).map_err(|e| e.to_string()))
                    .collect();
            }
        };
        outcomes
            .into_iter()
            .map(|o| match o.result {
                Ok(sent) => Ok(root.join(sent.device_path)),
                Err(error) => Err(error.to_string()),
            })
            .collect()
    }

    fn change(&self, meanwhile: Meanwhile) {
        let add = |library: &mut Library| added(library.import(&self.third).unwrap());
        match meanwhile {
            Meanwhile::Replaced => self.setup.library(|library| {
                library.remove(self.second).unwrap();
                assert_ne!(add(library), self.second);
            }),
            Meanwhile::ReplacedElsewhere => {
                let root = self.setup.dir.path().join("library");
                let mut library = Library::open(&root).unwrap();
                library.remove(self.second).unwrap();
                library.set_setting("highest_book_id", None).unwrap();
                assert_eq!(add(&mut library), self.second);
            }
            Meanwhile::Restored => {
                let restored = self
                    .setup
                    .library(|library| library.restore_snapshot(&self.snapshot));
                assert!(matches!(restored, Err(Error::CannotRestore(_))));
            }
            Meanwhile::Edited => {
                self.setup.library(|library| {
                    retitle(library, self.setup.id, "First, edited");
                    retitle(library, self.second, "Second, edited");
                });
            }
        }
    }

    /// Every file on both devices, by path.
    fn on_devices(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut folders = vec![
            self.setup.kobo.mount().join("KEpub"),
            self.kindle_root.join("documents"),
        ];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                if entry.path().is_dir() {
                    folders.push(entry.path());
                } else {
                    files.insert(entry.path(), fs::read(entry.path()).unwrap());
                }
            }
        }
        files
    }
}

/// An update changed another book's file: `[1, 2]` was being updated when book 2
/// was removed and the next book added got its id. Each job is a test of its
/// own, so the log shows how long it took.
fn never_takes_another_book_for_one_that_went(job: Job) {
    for meanwhile in [
        Meanwhile::Replaced,
        Meanwhile::ReplacedElsewhere,
        Meanwhile::Restored,
        Meanwhile::Edited,
    ] {
        let case = format!("{job:?}, {meanwhile:?}");
        case_finishes(&case.clone(), move || {
            let two = Two::new(job);
            let before = two.on_devices();
            let (gate, hold) = gate();
            let results = thread::scope(|s| {
                let working = s.spawn(|| two.run(job, Some(Stop::Converting(gate))));
                hold.reached.recv().unwrap();
                two.change(meanwhile);
                hold.go_on.send(()).unwrap();
                // For the second, if it gets that far.
                let _ = hold.go_on.send(());
                working.join().unwrap()
            });
            assert!(results[0].is_ok(), "{case}: {results:?}");
            let gone = matches!(
                meanwhile,
                Meanwhile::Replaced | Meanwhile::ReplacedElsewhere
            );
            assert_eq!(results[1].is_err(), gone, "{case}");
            if meanwhile == Meanwhile::Edited && job != Job::Export {
                // Only the second was read after it was edited.
                two.setup.library(|library| {
                    let copies = [SERIAL, two.kindle.serial().as_str()]
                        .into_iter()
                        .flat_map(|serial| library.device_copies(&serial.into()).unwrap());
                    for copy in copies {
                        let edited = library.book(copy.book_id).unwrap().modified_at;
                        let stale = edited > copy.sent_at;
                        assert_eq!(stale, copy.book_id == two.setup.id, "{case}");
                    }
                });
            }
            if !gone {
                return;
            }
            // Nothing but the first book was written, and nothing says the
            // new one is on a device.
            let first = results[0].as_ref().unwrap();
            for (path, bytes) in two.on_devices() {
                assert!(
                    path == *first
                        || path.extension().is_some_and(|e| e == "jpg")
                        || before.get(&path) == Some(&bytes),
                    "{case}: {} changed",
                    path.display()
                );
            }
            two.setup.library(|library| {
                for book in library.books().unwrap() {
                    let copies = [SERIAL, two.kindle.serial().as_str()]
                        .into_iter()
                        .flat_map(|serial| library.device_copies(&serial.into()).unwrap())
                        .filter(|copy| copy.book_id == book.id)
                        .count();
                    let sent = job != Job::Export && book.id == two.setup.id;
                    assert_eq!(copies > 0, sent, "{case}");
                }
            });
        });
    }
}

#[test]
fn a_kobo_send_never_takes_another_book_for_one_that_went() {
    never_takes_another_book_for_one_that_went(Job::KoboSend);
}

#[test]
fn a_kobo_update_never_takes_another_book_for_one_that_went() {
    never_takes_another_book_for_one_that_went(Job::KoboUpdate);
}

#[test]
fn a_kindle_send_never_takes_another_book_for_one_that_went() {
    never_takes_another_book_for_one_that_went(Job::KindleSend);
}

#[test]
fn a_kindle_update_never_takes_another_book_for_one_that_went() {
    never_takes_another_book_for_one_that_went(Job::KindleUpdate);
}

#[test]
fn an_export_never_takes_another_book_for_one_that_went() {
    never_takes_another_book_for_one_that_went(Job::Export);
}

/// While a book is copied nothing reads its file, but the batch still has ids
/// to get to.
#[test]
fn no_snapshot_is_restored_until_a_batch_is_done() {
    for job in [
        Job::KoboSend,
        Job::KoboUpdate,
        Job::KindleSend,
        Job::KindleUpdate,
    ] {
        case_finishes(&format!("{job:?}"), move || {
            let two = Two::new(job);
            let (gate, hold) = gate();
            let results = thread::scope(|s| {
                let working = s.spawn(|| two.run(job, Some(Stop::Copying(gate))));
                hold.reached.recv().unwrap();
                two.change(Meanwhile::Restored);
                hold.go_on.send(()).unwrap();
                working.join().unwrap()
            });
            assert!(results.iter().all(Result::is_ok), "{job:?}: {results:?}");
            let snapshot = &two.snapshot;
            let restored = two.setup.library(|l| l.restore_snapshot(snapshot));
            assert!(restored.is_ok(), "{job:?}");
        });
    }
}

/// Another Kobo got the rest of a batch when it was connected in place of the
/// one being sent to, and they were recorded as on the first.
#[test]
fn a_batch_stops_if_its_kobo_is_swapped_for_another() {
    for job in [Job::KoboSend, Job::KoboUpdate] {
        case_finishes(&format!("{job:?}"), move || {
            let two = Two::new(job);
            let before = two.on_devices();
            let copies = || {
                two.setup
                    .library(|l| l.device_copies(&SERIAL.into()).unwrap())
            };
            let recorded: Vec<_> = copies().into_iter().map(|c| c.sent_at).collect();
            let (gate, hold) = gate();
            let results = thread::scope(|s| {
                let working = s.spawn(|| two.run(job, Some(Stop::Converting(gate))));
                hold.reached.recv().unwrap();
                fs::write(
                    two.setup.kobo.mount().join(".kobo/version"),
                    VERSION.replace(SERIAL, "N000000000009"),
                )
                .unwrap();
                hold.go_on.send(()).unwrap();
                working.join().unwrap()
            });
            for result in &results {
                let error = result.as_ref().unwrap_err();
                assert!(error.contains("isn't connected any more"), "{error}");
            }
            assert_eq!(two.on_devices(), before, "{job:?}");
            let after: Vec<_> = copies().into_iter().map(|c| c.sent_at).collect();
            assert_eq!(after, recorded, "{job:?}");
        });
    }
}

/// If a Kobo is back by the end of an update, a database that couldn't be
/// closed properly is reported, though a book says it was unplugged.
#[test]
fn an_update_reports_a_damaged_database_once_its_kobo_is_back() {
    for damaged in [false, true] {
        let two = Two::new(Job::KoboUpdate);
        let kobo = &two.setup.kobo;
        let version = kobo.mount().join(".kobo/version");
        let database = kobo.mount().join(".kobo/KoboReader.sqlite");
        let report = |progress| match progress {
            Progress::Preparing { .. } => {
                fs::write(&version, VERSION.replace(SERIAL, "N000000000009")).unwrap();
            }
            Progress::Failed { .. } => {
                fs::write(&version, VERSION).unwrap();
                if damaged {
                    // Loses a table's page, which the closing check finds.
                    let lose = "CREATE TABLE lost (x); PRAGMA writable_schema = ON;
                                DELETE FROM sqlite_master WHERE name = 'lost';";
                    let other = rusqlite::Connection::open(&database).unwrap();
                    other.execute_batch(lose).unwrap();
                }
            }
            _ => {}
        };
        let updated = update_on_device(
            &mut two.setup.library.clone(),
            kobo,
            &ConvertFor(Job::KoboUpdate, None),
            &two.setup.dir.path().join("backups"),
            &[two.setup.id],
            report,
        );
        if damaged {
            let rolled_back = matches!(updated, Err(parallax_device_kobo::Error::RolledBack(_)));
            assert!(rolled_back, "{updated:?}");
        } else {
            let error = updated.unwrap().remove(0).result.unwrap_err();
            assert!(error.to_string().contains("isn't connected any more"));
        }
    }
}
