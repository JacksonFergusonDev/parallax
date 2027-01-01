//! Sending a batch of books to any device: the progress events, what came of
//! each book, and the loop that reports both.

use std::fmt::Display;

use parallax_device::DeviceKind;
use parallax_library::{BookKey, FileHold, LibraryHandle};
use parallax_types::{BookId, ContentId, DevicePath};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case", tag = "stage")]
pub enum Progress {
    Preparing {
        index: usize,
        total: usize,
        file: String,
    },
    Converting {
        index: usize,
        total: usize,
        file: String,
    },
    ProcessingComic {
        index: usize,
        total: usize,
        file: String,
        page: usize,
        pages: usize,
    },
    Copying {
        index: usize,
        total: usize,
        file: String,
        bytes: u64,
        total_bytes: u64,
    },
    Done {
        index: usize,
        total: usize,
        file: String,
        device_path: DevicePath,
    },
    Failed {
        index: usize,
        total: usize,
        file: String,
        error: String,
    },
}

/// Why a book didn't go onto a device, or its copy there wasn't updated.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The device still has the copy sent earlier, perhaps under another name.
    #[error("already on the {} as {path}", noun(*.device))]
    AlreadySent {
        device: DeviceKind,
        path: DevicePath,
    },
    /// A file the library has no record of sending has the name this book
    /// would get.
    #[error("{path} is already on the {}", noun(*.device))]
    PathTaken {
        device: DeviceKind,
        path: DevicePath,
    },
    /// There is no copy to update.
    #[error("{}", not_on_device(*.0))]
    NotOnDevice(DeviceKind),
    #[error("{}", not_enough_space(*.device, *.needed, *.free))]
    NotEnoughSpace {
        device: DeviceKind,
        needed: u64,
        free: u64,
    },
    /// Nickel has no record of the comic yet, so there are no details to update.
    #[error(
        "Your Kobo hasn't added this comic to its library yet. Eject your Kobo, then update it again."
    )]
    NotImportedByKobo,
    #[error(
        "Parallax kept your existing Kobo copy because the update could move your reading position or annotations."
    )]
    WouldMovePlace,
    /// The copy on the Kindle is in a format Parallax doesn't write.
    #[error("{0} isn't an AZW3 Parallax sent; remove it and send the book again")]
    NotReplaceable(DevicePath),
    /// A loose file with this extension, which a Kindle can't open.
    #[error("a Kindle can't open .{0} files; add it to your library and send it from there")]
    UnsupportedFile(String),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error(transparent)]
    Convert(#[from] parallax_convert::Error),
    #[error(transparent)]
    Comic(parallax_comic::prepare::Error),
    #[error(transparent)]
    Kobo(parallax_device_kobo::Error),
    #[error(transparent)]
    Kindle(parallax_device_kindle::Error),
    /// A temporary file on this computer couldn't be read or written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

// Each of these also reports one of the failures above in its own terms, so a
// caller finds it under one variant.

impl From<parallax_comic::prepare::Error> for SendError {
    fn from(error: parallax_comic::prepare::Error) -> Self {
        match error {
            parallax_comic::prepare::Error::Convert(error) => Self::Convert(error),
            error => Self::Comic(error),
        }
    }
}

impl From<parallax_device_kobo::Error> for SendError {
    fn from(error: parallax_device_kobo::Error) -> Self {
        match error {
            parallax_device_kobo::Error::AlreadyOnDevice(path) => Self::PathTaken {
                device: DeviceKind::Kobo,
                path,
            },
            error => Self::Kobo(error),
        }
    }
}

impl From<parallax_device_kindle::Error> for SendError {
    fn from(error: parallax_device_kindle::Error) -> Self {
        match error {
            parallax_device_kindle::Error::NoSpace { needed, free } => Self::NotEnoughSpace {
                device: DeviceKind::Kindle,
                needed,
                free,
            },
            error => Self::Kindle(error),
        }
    }
}

fn noun(device: DeviceKind) -> &'static str {
    match device {
        DeviceKind::Kobo => "device",
        DeviceKind::Kindle => "Kindle",
    }
}

fn not_on_device(device: DeviceKind) -> &'static str {
    match device {
        DeviceKind::Kobo => "not on the device",
        DeviceKind::Kindle => "this book isn't on the Kindle",
    }
}

fn not_enough_space(device: DeviceKind, needed: u64, free: u64) -> String {
    match device {
        DeviceKind::Kobo => {
            format!("Not enough free space on the Kobo ({needed} bytes needed, {free} available)")
        }
        // As the Kindle crate words it.
        DeviceKind::Kindle => parallax_device_kindle::Error::NoSpace { needed, free }.to_string(),
    }
}

type SendResult<E> = Result<SentInfo, E>;

/// `E` is a [`SendError`] for a device; emailing a book fails in its own ways.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[cfg_attr(feature = "bindings", specta(bound = ""))]
#[serde(bound = "E: Display")]
pub struct SendOutcome<E = SendError> {
    /// What was sent: a file path, or a library book's title.
    pub source: String,
    pub book_id: Option<BookId>,
    #[serde(serialize_with = "crate::wire::result")]
    #[cfg_attr(feature = "bindings", specta(type = SendResult<String>))]
    pub result: SendResult<E>,
}
const _: fn(SendOutcome<String>) -> SendResult<String> = |outcome| outcome.result;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SentInfo {
    pub device_path: DevicePath,
    pub content_id: ContentId,
    pub bytes: u64,
    /// Comic pages left out because they aren't readable images.
    pub skipped_pages: Vec<String>,
    /// Only the title, author and series were updated; the file on the
    /// device was left as it was (a comic that is there as its original CBZ).
    pub details_only: bool,
}

pub(crate) type Stage<'a> = &'a dyn Fn(usize, usize, String) -> Progress;

pub(crate) fn copy_progress(stage: &mut dyn FnMut(Stage<'_>)) -> impl FnMut(u64, u64) + '_ {
    move |bytes, total_bytes| {
        stage(&|index, total, file| Progress::Copying {
            index,
            total,
            file,
            bytes,
            total_bytes,
        });
    }
}

/// Library books chosen for a batch, each with its title for `run_batch`.
/// Choose them before waiting for a device, so that what's sent is what was
/// asked for. The books themselves are read when their turns come, so an edit
/// made meanwhile goes along, and one that has gone is reported. Until this is
/// dropped, an id can't become another book's.
pub struct ChosenBooks {
    pub(crate) books: Vec<(String, BookKey)>,
    pub(crate) hold: FileHold,
}

/// What a batch takes: [`ChosenBooks`], or ids where nothing has to wait.
pub trait Choose {
    fn choose(self, library: &mut impl LibraryHandle) -> ChosenBooks;
}

impl Choose for ChosenBooks {
    fn choose(self, _: &mut impl LibraryHandle) -> ChosenBooks {
        self
    }
}

impl<T: AsRef<[BookId]> + ?Sized> Choose for &T {
    fn choose(self, library: &mut impl LibraryHandle) -> ChosenBooks {
        library.with(|library| ChosenBooks {
            books: self
                .as_ref()
                .iter()
                .map(|&id| {
                    let label = library
                        .book(id)
                        .map_or_else(|_| format!("Book {id}"), |book| book.title);
                    (label, library.key(id))
                })
                .collect(),
            hold: library.hold_ids(),
        })
    }
}

/// Runs `send` for each labelled item, wrapping it with stage and result events.
pub(crate) fn run_batch<T, E: Display>(
    batch: Vec<(String, T)>,
    mut on_progress: impl FnMut(Progress),
    mut send: impl FnMut(&str, T, &mut dyn FnMut(Stage<'_>)) -> SendOutcome<E>,
) -> Vec<SendOutcome<E>> {
    let total = batch.len();
    batch
        .into_iter()
        .enumerate()
        .map(|(i, (file, item))| {
            let index = i + 1;
            let outcome = send(&file, item, &mut |stage: Stage<'_>| {
                on_progress(stage(index, total, file.clone()));
            });
            on_progress(match &outcome.result {
                Ok(info) => Progress::Done {
                    index,
                    total,
                    file,
                    device_path: info.device_path.clone(),
                },
                Err(error) => Progress::Failed {
                    index,
                    total,
                    file,
                    error: error.to_string(),
                },
            });
            outcome
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io;

    use DeviceKind::{Kindle, Kobo};

    use super::*;

    #[test]
    fn failures_read_as_they_always_have() {
        let path = || "KEpub/Dune.kepub.epub".to_owned();
        let space = |device| SendError::NotEnoughSpace {
            device,
            needed: 20,
            free: 10,
        };
        for (error, text) in [
            (
                SendError::AlreadySent {
                    device: Kobo,
                    path: path().into(),
                },
                "already on the device as KEpub/Dune.kepub.epub",
            ),
            (
                SendError::AlreadySent {
                    device: Kindle,
                    path: path().into(),
                },
                "already on the Kindle as KEpub/Dune.kepub.epub",
            ),
            (
                SendError::PathTaken {
                    device: Kobo,
                    path: path().into(),
                },
                "KEpub/Dune.kepub.epub is already on the device",
            ),
            (
                SendError::PathTaken {
                    device: Kindle,
                    path: path().into(),
                },
                "KEpub/Dune.kepub.epub is already on the Kindle",
            ),
            (SendError::NotOnDevice(Kobo), "not on the device"),
            (
                SendError::NotOnDevice(Kindle),
                "this book isn't on the Kindle",
            ),
            (
                space(Kobo),
                "Not enough free space on the Kobo (20 bytes needed, 10 available)",
            ),
            (
                space(Kindle),
                "not enough space on the Kindle: needs 20 bytes, 10 free",
            ),
            (
                SendError::NotImportedByKobo,
                "Your Kobo hasn't added this comic to its library yet. Eject your Kobo, then update it again.",
            ),
            (
                SendError::WouldMovePlace,
                "Parallax kept your existing Kobo copy because the update could move your reading position or annotations.",
            ),
            (
                SendError::NotReplaceable("documents/a.mobi".into()),
                "documents/a.mobi isn't an AZW3 Parallax sent; remove it and send the book again",
            ),
            (
                SendError::UnsupportedFile("cbz".into()),
                "a Kindle can't open .cbz files; add it to your library and send it from there",
            ),
            (
                parallax_library::Error::NotFound(BookId::new(7)).into(),
                "no book with id 7",
            ),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn a_failure_is_the_same_variant_wherever_it_was_noticed() {
        use parallax_comic::prepare::Error as Comic;
        use parallax_convert::Error as Convert;

        let taken = parallax_device_kobo::Error::AlreadyOnDevice("KEpub/a.epub".into());
        let text = taken.to_string();
        let taken = SendError::from(taken);
        assert_eq!(taken.to_string(), text);
        assert!(matches!(taken, SendError::PathTaken { device: Kobo, .. }));

        let full = parallax_device_kindle::Error::NoSpace { needed: 2, free: 1 };
        let text = full.to_string();
        let full = SendError::from(full);
        assert_eq!(full.to_string(), text);
        assert!(matches!(
            full,
            SendError::NotEnoughSpace {
                device: Kindle,
                needed: 2,
                free: 1
            }
        ));

        let comic = SendError::from(Comic::Convert(Convert::NotFound("bin".into())));
        assert!(matches!(comic, SendError::Convert(Convert::NotFound(_))));
        assert!(matches!(
            SendError::from(Comic::NoReadablePages),
            SendError::Comic(Comic::NoReadablePages)
        ));
    }

    #[test]
    fn outcomes_serialize_failures_as_their_message() {
        let outcome = |result| SendOutcome {
            source: "Dune".into(),
            book_id: Some(BookId::new(1)),
            result,
        };
        let failed = outcome(Err(SendError::Io(io::Error::other("disk gone"))));
        assert_eq!(
            serde_json::to_string(&failed).unwrap(),
            r#"{"source":"Dune","book_id":1,"result":{"Err":"disk gone"}}"#
        );
        let sent = outcome(Ok(SentInfo {
            device_path: "a".into(),
            content_id: "b".into(),
            bytes: 3,
            skipped_pages: Vec::new(),
            details_only: false,
        }));
        assert_eq!(
            serde_json::to_string(&sent).unwrap(),
            r#"{"source":"Dune","book_id":1,"result":{"Ok":{"device_path":"a","content_id":"b","bytes":3,"skipped_pages":[],"details_only":false}}}"#
        );
    }
}
