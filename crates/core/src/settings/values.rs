//! What the settings with a few fixed values can hold, where no crate below
//! has the type already. No value, or one not listed here, means the default.

use parallax_types::text_enum;

/// A view to open on other than the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenView {
    Reading,
    /// Where you left off, which [`LastView`] records.
    Last,
}

text_enum!(OpenView {
    Reading = "reading",
    Last = "last",
});

/// A view of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastView {
    Library,
    Device,
    Reading,
}

text_enum!(LastView {
    Library = "library",
    Device = "device",
    Reading = "reading",
});

/// How many reader windows there are, other than one for each book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderWindows {
    One,
}

text_enum!(ReaderWindows { One = "one" });

/// How far first-run setup has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStage {
    Started,
    Skipped,
    Done,
}

text_enum!(SetupStage {
    Started = "started",
    Skipped = "skipped",
    Done = "done",
});

/// What secures the connection to the mail server, other than STARTTLS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// TLS from the start.
    Tls,
}

text_enum!(SmtpSecurity { Tls = "tls" });

/// What to do with a comic's double-page spreads, other than splitting them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComicSpreads {
    KeepWhole,
    WholeThenHalves,
}

text_enum!(ComicSpreads {
    KeepWhole = "keep_whole",
    WholeThenHalves = "whole_then_halves",
});
