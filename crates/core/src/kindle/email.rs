//! Send to Kindle by email: each library book goes as an EPUB attachment to
//! the user's `@kindle.com` address, where Amazon converts it and delivers it
//! to their Kindles. No cable, so it works with any Kindle.
//!
//! The sending address must be on the Amazon account's Approved Personal
//! Document E-mail List, or Amazon drops the message. Amazon accepts up to
//! 50 MB per email, so each book goes in its own email. The SMTP password is
//! kept in the system keychain, never in the library.

use lettre::address::AddressError;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};
use parallax_library::{Book, Format, Library, LibraryHandle};
use parallax_types::{BookId, ContentId};
use serde::{Deserialize, Serialize};

use crate::settings::{
    KINDLE_EMAIL_TO, SMTP_FROM, SMTP_HOST, SMTP_PORT, SMTP_SECURITY, SMTP_USER, SmtpSecurity, Text,
};
use crate::transfer::{Choose, ChosenBooks, Progress, SendOutcome, SentInfo, run_batch};

/// Where the system keychain holds the SMTP password.
pub const KEYCHAIN_SERVICE: &str = "Parallax SMTP";

/// Amazon's limit for one email, attachments included.
pub const MAX_EMAIL_BYTES: u64 = 50 * 1024 * 1024;

/// What's missing before an email can be sent, in words for the user. All of
/// it is put right in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SetupProblem {
    #[error("Add your Kindle's email address (it ends in @kindle.com) in Settings › Kindle.")]
    KindleAddress,
    #[error("Add your email account's outgoing mail server and user name in Settings › Kindle.")]
    Server,
    #[error("The sending address in Settings › Kindle isn't a valid email address.")]
    SendingAddress,
    #[error("Add your email account's password in Settings › Kindle.")]
    Password,
}

/// The system keychain couldn't be read or changed.
#[derive(Debug, thiserror::Error)]
#[error("{}", format_keyring_error(.0))]
pub struct KeychainError(#[source] keyring::Error);

impl From<keyring::Error> for KeychainError {
    /// Drops the bytes read from the keychain, which are the password, so
    /// that nothing printing or logging this error can show them.
    fn from(error: keyring::Error) -> Self {
        Self(match error {
            keyring::Error::BadEncoding(_) => keyring::Error::BadEncoding(Vec::new()),
            keyring::Error::BadDataFormat(_, cause) => {
                keyring::Error::BadDataFormat(Vec::new(), cause)
            }
            error => error,
        })
    }
}

/// Why no email could be sent.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Setup(#[from] SetupProblem),
    #[error(transparent)]
    Keychain(#[from] KeychainError),
    /// The mail server's name can't be used for a secure connection.
    #[error(transparent)]
    Server(#[from] smtp::Error),
}

/// Why one book wasn't emailed.
#[derive(Debug, thiserror::Error)]
pub enum BookError {
    #[error("Send to Kindle doesn't take comics (CBZ)")]
    Comic,
    #[error("too large to email ({} MB; Amazon takes up to 50 MB)", .bytes / 1_000_000)]
    TooLarge { bytes: u64 },
    #[error(transparent)]
    Message(#[from] MessageError),
    #[error("couldn't send the email: {0}")]
    Send(#[source] smtp::Error),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Why an email couldn't be put together for a book.
#[derive(Debug, thiserror::Error)]
pub enum MessageError {
    #[error("sending address: {0}")]
    SendingAddress(#[source] AddressError),
    #[error("Kindle address: {0}")]
    KindleAddress(#[source] AddressError),
    #[error(transparent)]
    Build(#[from] lettre::error::Error),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct EmailSettings {
    /// The Kindle's address, e.g. `name_abc@kindle.com`.
    pub to: String,
    pub host: String,
    pub port: Option<u16>,
    pub user: String,
    /// The approved sender; the SMTP user when empty.
    pub from: String,
    /// Implicit TLS (usually port 465) instead of STARTTLS (587).
    pub tls: bool,
}

impl EmailSettings {
    pub fn load(library: &Library) -> Self {
        let get = |text: Text| text.get(library).unwrap_or_default();
        Self {
            to: get(KINDLE_EMAIL_TO),
            host: get(SMTP_HOST),
            port: SMTP_PORT.get(library),
            user: get(SMTP_USER),
            from: get(SMTP_FROM),
            tls: SMTP_SECURITY.get(library) == Some(SmtpSecurity::Tls),
        }
    }

    pub fn save(&self, library: &Library) -> parallax_library::Result<()> {
        let set = |key, value: &str| {
            let value = value.trim();
            library.set_setting(key, (!value.is_empty()).then_some(value))
        };
        set(KINDLE_EMAIL_TO.key, &self.to)?;
        set(SMTP_HOST.key, &self.host)?;
        set(SMTP_PORT.key, &self.port.map_or_default(|p| p.to_string()))?;
        set(SMTP_USER.key, &self.user)?;
        set(SMTP_FROM.key, &self.from)?;
        let security = self.tls.then_some(SmtpSecurity::Tls);
        set(SMTP_SECURITY.key, security.map_or("", SmtpSecurity::as_str))
    }

    fn sender(&self) -> &str {
        if self.from.trim().is_empty() {
            self.user.trim()
        } else {
            self.from.trim()
        }
    }

    /// What's missing before an email can be sent, apart from the password.
    pub fn problem(&self) -> Option<SetupProblem> {
        if !self.to.trim().to_lowercase().ends_with("@kindle.com")
            && !self.to.trim().to_lowercase().ends_with("@free.kindle.com")
        {
            return Some(SetupProblem::KindleAddress);
        }
        if self.host.trim().is_empty() || self.user.trim().is_empty() {
            return Some(SetupProblem::Server);
        }
        if self.sender().parse::<Mailbox>().is_err() {
            return Some(SetupProblem::SendingAddress);
        }
        None
    }
}

fn keychain(user: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYCHAIN_SERVICE, user)
}

fn format_keyring_error(err: &keyring::Error) -> String {
    format_keyring_error_for_platform(err, cfg!(target_os = "linux"))
}

fn format_keyring_error_for_platform(err: &keyring::Error, is_linux: bool) -> String {
    match err {
        keyring::Error::NoEntry => SetupProblem::Password.to_string(),
        keyring::Error::NoDefaultStore => {
            if is_linux {
                "Parallax couldn't reach your system keyring. Make sure a Secret Service provider (such as GNOME Keyring or KWallet) is installed and running.".to_owned()
            } else {
                "Parallax couldn't reach your system credential store to read or save your email password.".to_owned()
            }
        }
        keyring::Error::PlatformFailure(cause) | keyring::Error::NoStorageAccess(cause) => {
            if is_linux {
                format!(
                    "Parallax couldn't access your system keyring ({cause}). Make sure your Secret Service keyring (such as GNOME Keyring or KWallet) is running and unlocked."
                )
            } else {
                format!(
                    "Parallax couldn't access your system credential store ({cause}). Unlock your keychain or credential manager and try again."
                )
            }
        }
        other => {
            format!("Couldn't read or save your email password in the system keychain: {other}")
        }
    }
}

/// Stores the SMTP password in the keychain, or removes it when empty.
pub fn set_password(user: &str, password: &str) -> Result<(), KeychainError> {
    let entry = keychain(user)?;
    if password.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    } else {
        Ok(entry.set_password(password)?)
    }
}

/// Whether a password is stored for `user`.
pub fn has_password(user: &str) -> bool {
    !user.is_empty()
        && keychain(user)
            .and_then(|entry| entry.get_password())
            .is_ok()
}

fn transport(settings: &EmailSettings, password: String) -> Result<SmtpTransport, smtp::Error> {
    let host = settings.host.trim();
    let builder = if settings.tls {
        SmtpTransport::relay(host)
    } else {
        SmtpTransport::starttls_relay(host)
    }?;
    let builder = match settings.port {
        Some(port) => builder.port(port),
        None => builder,
    };
    Ok(builder
        .credentials(Credentials::new(settings.user.trim().to_owned(), password))
        .build())
}

/// The email for one book.
pub fn message(
    settings: &EmailSettings,
    book: &Book,
    epub: Vec<u8>,
) -> Result<Message, MessageError> {
    let from: Mailbox = settings
        .sender()
        .parse()
        .map_err(MessageError::SendingAddress)?;
    let to: Mailbox = settings
        .to
        .trim()
        .parse()
        .map_err(MessageError::KindleAddress)?;
    let name = attachment_name(book);
    Ok(Message::builder()
        .from(from)
        .to(to)
        .subject(book.title.clone())
        .multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(String::from("Sent from Parallax.")))
                .singlepart(Attachment::new(name).body(
                    epub,
                    ContentType::parse("application/epub+zip").expect("a valid media type"),
                )),
        )?)
}

/// `Title - Author.epub`, safe as an attachment name.
pub fn attachment_name(book: &Book) -> String {
    parallax_device_kindle::transfer::file_name(&book.title, &book.authors, "epub")
}

/// Emails each library book to the Kindle address. Comics aren't sent:
/// Send to Kindle doesn't take CBZ.
pub fn send_books(
    library: &mut impl LibraryHandle,
    settings: &EmailSettings,
    ids: &[BookId],
    on_progress: impl FnMut(Progress),
) -> Result<Vec<SendOutcome<BookError>>, Error> {
    if let Some(problem) = settings.problem() {
        return Err(problem.into());
    }
    let password = keychain(settings.user.trim())
        .and_then(|entry| entry.get_password())
        .map_err(|e| match e {
            keyring::Error::NoEntry => Error::Setup(SetupProblem::Password),
            e => Error::Keychain(e.into()),
        })?;
    let mailer = transport(settings, password)?;
    let send = |email: &Message| mailer.send(email).map(drop).map_err(BookError::Send);
    Ok(send_each(library, settings, ids, send, on_progress))
}

fn send_each(
    library: &mut impl LibraryHandle,
    settings: &EmailSettings,
    ids: &[BookId],
    mut send: impl FnMut(&Message) -> Result<(), BookError>,
    on_progress: impl FnMut(Progress),
) -> Vec<SendOutcome<BookError>> {
    let ChosenBooks { books, hold: _hold } = ids.choose(library);
    run_batch(books, on_progress, |label, key, stage| {
        let id = key.id;
        let result = (|| {
            let source = library.with(|library| library.source_of(&key))?;
            if source.book.format == Format::Cbz {
                return Err(BookError::Comic);
            }
            stage(&|index, total, file| Progress::Preparing { index, total, file });
            let work = tempfile::tempdir()?;
            let epub = work.path().join("book.epub");
            source.export(&epub, None)?;
            // The copy is made, so the book's own file is no longer needed.
            let book = source.book.clone();
            drop(source);
            let data = std::fs::read(&epub)?;
            let bytes = data.len() as u64;
            // Base64 makes attachments a third larger.
            if bytes * 4 / 3 > MAX_EMAIL_BYTES {
                return Err(BookError::TooLarge { bytes });
            }
            stage(&|index, total, file| Progress::Copying {
                index,
                total,
                file,
                bytes: 0,
                total_bytes: bytes,
            });
            let email = message(settings, &book, data)?;
            send(&email)?;
            Ok(SentInfo {
                device_path: settings.to.trim().into(),
                content_id: ContentId::default(),
                bytes,
                skipped_pages: Vec::new(),
                details_only: false,
            })
        })();
        SendOutcome {
            source: label.to_owned(),
            book_id: Some(id),
            result,
        }
    })
}

#[cfg(test)]
mod tests {
    use parallax_library::SnapshotOp;

    use super::*;

    fn settings() -> EmailSettings {
        EmailSettings {
            to: "reader_x1@kindle.com".into(),
            host: "smtp.example.com".into(),
            port: Some(587),
            user: "me@example.com".into(),
            from: String::new(),
            tls: false,
        }
    }

    #[test]
    fn problems_in_words() {
        assert_eq!(settings().problem(), None);
        let mut s = settings();
        s.to = "me@gmail.com".into();
        assert!(s.problem().unwrap().to_string().contains("@kindle.com"));
        let mut s = settings();
        s.host.clear();
        assert!(s.problem().unwrap().to_string().contains("server"));
        let mut s = settings();
        s.user = "not an address".into();
        assert!(s.problem().unwrap().to_string().contains("valid"));
        s.from = "me@example.com".into();
        assert_eq!(s.problem(), None);
    }

    #[test]
    fn one_books_failures_in_words() {
        assert_eq!(
            BookError::TooLarge { bytes: 61_500_000 }.to_string(),
            "too large to email (61 MB; Amazon takes up to 50 MB)"
        );
        let mut s = settings();
        s.to = "nobody".into();
        let error = message(&s, &test_book(), Vec::new()).unwrap_err();
        assert!(matches!(error, MessageError::KindleAddress(_)));
        assert!(
            BookError::from(error)
                .to_string()
                .starts_with("Kindle address: ")
        );
    }

    #[test]
    fn builds_message_with_epub() {
        let mut book = test_book();
        book.title = "The Enchiridion".into();
        book.authors = vec!["Epictetus".into()];
        let email = message(&settings(), &book, b"PK epub".to_vec()).unwrap();
        let raw = String::from_utf8_lossy(&email.formatted()).into_owned();
        assert!(raw.contains("To: reader_x1@kindle.com"));
        assert!(raw.contains("From: me@example.com"));
        assert!(raw.contains("application/epub+zip"));
        assert!(raw.contains("The Enchiridion - Epictetus.epub"));
    }

    #[test]
    fn keyring_errors_give_clear_guidance() {
        let missing = format_keyring_error_for_platform(&keyring::Error::NoEntry, false);
        assert!(missing.contains("Settings › Kindle"), "{missing}");
        assert_eq!(
            missing,
            format_keyring_error_for_platform(&keyring::Error::NoEntry, true)
        );

        let linux_store = format_keyring_error_for_platform(&keyring::Error::NoDefaultStore, true);
        assert!(linux_store.contains("Secret Service"), "{linux_store}");
        assert!(linux_store.contains("GNOME Keyring"), "{linux_store}");
        assert!(linux_store.contains("KWallet"), "{linux_store}");

        let other_store = format_keyring_error_for_platform(&keyring::Error::NoDefaultStore, false);
        assert!(other_store.contains("credential store"), "{other_store}");
        assert!(!other_store.contains("Secret Service"), "{other_store}");

        let failure = keyring::Error::PlatformFailure(Box::new(std::io::Error::other("locked")));
        let linux_failure = format_keyring_error_for_platform(&failure, true);
        assert!(linux_failure.contains("Secret Service"), "{linux_failure}");
        assert!(linux_failure.contains("locked"), "{linux_failure}");

        let other_failure = format_keyring_error_for_platform(&failure, false);
        assert!(
            other_failure.contains("credential store"),
            "{other_failure}"
        );
        assert!(other_failure.contains("locked"), "{other_failure}");
    }

    #[test]
    fn keychain_errors_never_hold_the_password() {
        use std::error::Error as _;

        let password = b"secret".to_vec();
        let bytes = format!("{password:?}");
        let cause = || Box::new(std::io::Error::other("not base64"));
        for error in [
            keyring::Error::BadEncoding(password.clone()),
            keyring::Error::BadDataFormat(password.clone(), cause()),
        ] {
            assert!(format!("{error:?}").contains(&bytes));
            let text = format_keyring_error(&error);
            let error = Error::from(KeychainError::from(error));
            assert_eq!(error.to_string(), text);
            let mut next: Option<&dyn std::error::Error> = Some(&error);
            while let Some(error) = next {
                let shown = format!("{error:?} {error:#?} {error}");
                assert!(!shown.contains("115"), "{shown}");
                assert!(!shown.contains("secret"), "{shown}");
                next = error.source();
            }
            // The keyring's own error is still there to match on.
            assert!(error.source().is_some());
        }
    }

    #[test]
    fn outcomes_serialize_failures_as_their_message() {
        let outcome = SendOutcome {
            source: "Dune".into(),
            book_id: Some(BookId::new(1)),
            result: Err(BookError::Comic),
        };
        assert_eq!(
            serde_json::to_string(&outcome).unwrap(),
            r#"{"source":"Dune","book_id":1,"result":{"Err":"Send to Kindle doesn't take comics (CBZ)"}}"#
        );
    }

    /// Emailing a book takes long enough to change the library meanwhile.
    #[test]
    fn a_book_that_goes_before_its_turn_isnt_replaced_by_its_ids_next_owner() {
        #[derive(Clone)]
        struct Shared(std::rc::Rc<std::cell::RefCell<Library>>);
        impl LibraryHandle for Shared {
            fn with<T>(&mut self, step: impl FnOnce(&mut Library) -> T) -> T {
                step(&mut self.0.borrow_mut())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let titled = |title: &str| {
            let mut scratch = Library::open(dir.path().join("scratch")).unwrap();
            let epub = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/epub/minimal.epub");
            scratch.import(&epub).unwrap();
            let book = scratch.books().unwrap().remove(0);
            let mut edit = book.edit();
            edit.title = title.to_owned();
            scratch.update(book.id, &edit).unwrap();
            let out = dir.path().join(format!("{title}.epub"));
            scratch.source(book.id).unwrap().export(&out, None).unwrap();
            out
        };
        let files = ["First", "Second", "Third"].map(titled);
        for reused in [false, true] {
            let root = dir.path().join(format!("library-{reused}"));
            let mut library = Library::open(&root).unwrap();
            let import = |library: &mut Library, file| match library.import(file).unwrap() {
                parallax_library::ImportOutcome::Added { book, .. }
                | parallax_library::ImportOutcome::AlreadyInLibrary { book } => book.id,
            };
            let first = import(&mut library, &files[0]);
            let second = import(&mut library, &files[1]);
            library.snapshot(SnapshotOp::Tidy, None).unwrap();
            let mut library = Shared(std::rc::Rc::new(std::cell::RefCell::new(library)));
            let mut other = library.clone();
            let mut sent = 0;
            let outcomes = send_each(
                &mut library,
                &EmailSettings {
                    to: "me@kindle.com".into(),
                    user: "me@example.com".into(),
                    ..EmailSettings::default()
                },
                &[first, second],
                |_| {
                    sent += 1;
                    if reused {
                        // As an older version would.
                        let mut again = Library::open(&root).unwrap();
                        again.remove(second).unwrap();
                        again.set_setting("highest_book_id", None).unwrap();
                        assert_eq!(import(&mut again, &files[2]), second);
                    } else {
                        other.with(|library| {
                            let snapshot = library.snapshots()[0].file.clone();
                            assert!(matches!(
                                library.restore_snapshot(&snapshot),
                                Err(parallax_library::Error::CannotRestore(_))
                            ));
                            library.remove(second).unwrap();
                            import(library, &files[2]);
                        });
                    }
                    Ok(())
                },
                |_| {},
            );
            assert_eq!(sent, 1, "only the first is emailed");
            assert!(outcomes[0].result.is_ok());
            assert!(matches!(
                outcomes[1].result,
                Err(BookError::Library(parallax_library::Error::NotFound(id))) if id == second
            ));
        }
    }

    fn test_book() -> Book {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path()).unwrap();
        let epub = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/epub/minimal.epub");
        match lib.import(&epub).unwrap() {
            parallax_library::ImportOutcome::Added { book, .. }
            | parallax_library::ImportOutcome::AlreadyInLibrary { book } => book,
        }
    }
}
