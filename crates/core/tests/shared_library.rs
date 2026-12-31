//! Long work on a library that others are using. Each slow step is a converter
//! or progress report that stops until the test lets it go on, so nothing here
//! depends on timing: if the work held the library, the test would hang.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use parallax_convert::Converter;
use parallax_core::export::{
    BookFormat, DEFAULT_TEMPLATE, Destination, ExportOptions, export_books,
};
use parallax_core::ingest::import_file;
use parallax_core::kobo::catalog::books_on_device;
use parallax_core::kobo::send::send_library_books;
use parallax_core::transfer::{Progress, SendOutcome};
use parallax_device_kobo::KoboDevice;
use parallax_epub::Epub;
use parallax_library::{Error, ImportOutcome, Library, LibraryHandle};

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
    id: i64,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KOBOeReader");
        fs::create_dir_all(mount.join(".kobo")).unwrap();
        fs::write(mount.join(".kobo/version"), VERSION).unwrap();
        rusqlite::Connection::open(mount.join(".kobo/KoboReader.sqlite"))
            .unwrap()
            .execute_batch(include_str!(
                "../../../tests/fixtures/kobo/schema-db174.sql"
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
        self.library(|l| l.device_copies("N000000000001").unwrap().len())
    }
}

fn added(outcome: ImportOutcome) -> i64 {
    match outcome {
        ImportOutcome::Added { book, .. } => book.id,
        other @ ImportOutcome::AlreadyInLibrary { .. } => panic!("not added: {other:?}"),
    }
}

fn retitle(library: &mut Library, id: i64, title: &str) {
    let mut edit = library.book(id).unwrap().edit();
    edit.title = title.into();
    library.update(id, &edit).unwrap();
}

#[test]
fn a_book_edited_while_it_is_sent_is_out_of_date_on_the_kobo() {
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
}

#[test]
fn a_book_stays_until_its_copy_is_made_and_can_go_while_that_is_sent() {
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
}

#[test]
fn a_book_removed_before_its_turn_is_reported_and_not_sent() {
    let setup = Setup::new();
    setup.library(|library| library.remove(setup.id)).unwrap();
    let sent = setup.send(&Instant, |_| {});
    assert!(sent[0].result.is_err());
    assert_eq!(setup.copies(), 0);
}

#[test]
fn an_export_lets_go_of_the_library_while_it_converts() {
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
}

#[test]
fn an_amazon_book_converts_without_the_library_and_is_added_once() {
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
}
