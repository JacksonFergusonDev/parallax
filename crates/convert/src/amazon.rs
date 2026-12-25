//! Amazon formats (AZW3, MOBI, AZW, PRC, KFX) to EPUB, and EPUB to AZW3 for
//! Kindles, via boko.
//!
//! Files are recognised by their content, since `.azw` can hold any of them.
//! DRM is detected and refused, never removed.
//!
//! Release builds abort on panic, and these parsers read untrusted binary
//! files, so production conversion runs in a child process: [`ChildProcess`]
//! re-executes the current binary, which hands over to [`run_child_if_asked`]
//! at the top of `main`.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use boko::{Book, Format};

use crate::{Converter, Error, Result};

/// File extensions offered for Amazon books.
pub const EXTENSIONS: [&str; 5] = ["azw3", "azw", "mobi", "prc", "kfx"];

/// First argument that turns the current binary into a converter.
const CHILD_ARG: &str = "--parallax-amazon-to-epub";
/// The same, converting an EPUB to AZW3.
const CHILD_ARG_AZW3: &str = "--parallax-epub-to-azw3";
const EXIT_DRM: i32 = 3;
const EXIT_FAILED: i32 = 4;
/// Far longer than the largest real book takes. A damaged one could otherwise
/// keep a child busy, and the app waiting, for ever.
const TIME_LIMIT: Duration = Duration::from_mins(10);

const PDB_TYPE_OFFSET: usize = 60;
const MOBI_MAGIC: &[u8] = b"BOOKMOBI";
const KFX_MAGIC: &[u8] = b"CONT";
const ENCRYPTED_KFX_MAGIC: &[u8] = b"\xeaDRMION\xee";
const TOPAZ_MAGIC: &[u8] = b"TPZ0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A Mobipocket container: KF8 (AZW3), old MOBI, or a combo of both.
    Mobi,
    Kfx,
    EncryptedKfx,
    Topaz,
}

/// What kind of Amazon book `path` is, or `None` if it isn't one.
pub fn sniff(path: &Path) -> io::Result<Option<Kind>> {
    let mut head = Vec::with_capacity(PDB_TYPE_OFFSET + MOBI_MAGIC.len());
    File::open(path)?
        .take((PDB_TYPE_OFFSET + MOBI_MAGIC.len()) as u64)
        .read_to_end(&mut head)?;
    Ok(if head.get(PDB_TYPE_OFFSET..) == Some(MOBI_MAGIC) {
        Some(Kind::Mobi)
    } else if head.starts_with(KFX_MAGIC) {
        Some(Kind::Kfx)
    } else if head.starts_with(ENCRYPTED_KFX_MAGIC) {
        Some(Kind::EncryptedKfx)
    } else if head.starts_with(TOPAZ_MAGIC) {
        Some(Kind::Topaz)
    } else {
        None
    })
}

/// Converts in this process. A panic in the parser takes this process with
/// it, so outside tests use [`ChildProcess`].
#[derive(Debug, Clone, Copy, Default)]
pub struct InProcess;

impl Converter for InProcess {
    fn convert(&self, input: &Path, output: &Path) -> Result<()> {
        let result = export(input, output);
        if result.is_err() {
            let _ = fs::remove_file(output);
        }
        result
    }
}

fn export(input: &Path, output: &Path) -> Result<()> {
    let failed = |message: String| Error::Amazon {
        input: input.to_path_buf(),
        message,
    };
    let book = match sniff(input)? {
        Some(Kind::Mobi) => open_mobi(input),
        Some(Kind::Kfx) => Book::open_format(input, Format::Kfx),
        Some(Kind::EncryptedKfx) => return Err(Error::DrmProtected(input.to_path_buf())),
        Some(Kind::Topaz) => return Err(failed("Topaz books aren't supported".to_owned())),
        None => return Err(failed("not an Amazon book".to_owned())),
    };
    let book = book.map_err(|e| match e {
        boko::Error::DrmProtected(_) => Error::DrmProtected(input.to_path_buf()),
        other => failed(other.to_string()),
    })?;
    let mut file = File::create(output)?;
    book.export(Format::Epub, &mut file)
        .map_err(|e| failed(e.to_string()))
}

/// Converts an EPUB to AZW3 (KF8) in this process, for Kindles. As with
/// [`InProcess`], use [`ChildProcess::to_azw3`] outside tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct EpubToAzw3;

impl Converter for EpubToAzw3 {
    fn convert(&self, input: &Path, output: &Path) -> Result<()> {
        let result = export_azw3(input, output);
        if result.is_err() {
            let _ = fs::remove_file(output);
        }
        result
    }
}

fn export_azw3(input: &Path, output: &Path) -> Result<()> {
    let failed = |message: String| Error::Amazon {
        input: input.to_path_buf(),
        message,
    };
    let book = Book::open_format(input, Format::Epub).map_err(|e| match e {
        boko::Error::DrmProtected(_) => Error::DrmProtected(input.to_path_buf()),
        other => failed(other.to_string()),
    })?;
    let mut file = File::create(output)?;
    book.export(Format::Azw3, &mut file)
        .map_err(|e| failed(e.to_string()))
}

/// Opens the KF8 half when there is one: it has the book's real HTML and CSS,
/// while the older half of a combo file has neither stylesheets nor the
/// publisher's structure. boko picks by extension, which can't tell them apart.
fn open_mobi(input: &Path) -> boko::Result<Book> {
    match Book::open_format(input, Format::Azw3) {
        Err(boko::Error::UnsupportedFormat { .. }) => Book::open_format(input, Format::Mobi),
        result => result,
    }
}

/// Converts in a child process of `exe`, which must call
/// [`run_child_if_asked`] first thing in `main`.
#[derive(Debug, Clone)]
pub struct ChildProcess {
    exe: PathBuf,
    arg: &'static str,
    time_limit: Duration,
}

impl ChildProcess {
    /// Converts Amazon books to EPUB.
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self {
            exe: exe.into(),
            arg: CHILD_ARG,
            time_limit: TIME_LIMIT,
        }
    }

    /// Converts EPUBs to AZW3 instead, like [`EpubToAzw3`].
    #[must_use]
    pub fn to_azw3(mut self) -> Self {
        self.arg = CHILD_ARG_AZW3;
        self
    }

    /// The running executable.
    pub fn current() -> Result<Self> {
        Ok(Self::new(env::current_exe()?))
    }
}

impl Converter for ChildProcess {
    fn convert(&self, input: &Path, output: &Path) -> Result<()> {
        let mut command = Command::new(&self.exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.arg(self.arg).arg(input).arg(output);
        let finished = run_for(&mut command, self.time_limit)?;
        let failed = |message: String| {
            let _ = fs::remove_file(output);
            Error::Amazon {
                input: input.to_path_buf(),
                message,
            }
        };
        let Some((status, stderr)) = finished else {
            return Err(failed("the converter took too long".to_owned()));
        };
        match status.code() {
            Some(0) if output.is_file() => Ok(()),
            Some(EXIT_DRM) => Err(Error::DrmProtected(input.to_path_buf())),
            Some(EXIT_FAILED) => Err(failed(String::from_utf8_lossy(&stderr).trim().to_owned())),
            // The parser crashed; the app carries on without this book.
            _ => Err(failed(format!("the converter crashed ({status})"))),
        }
    }
}

/// Runs `command` and collects what it writes to stderr. `None` if it was
/// still running after `limit` and had to be stopped.
fn run_for(command: &mut Command, limit: Duration) -> io::Result<Option<(ExitStatus, Vec<u8>)>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let pipe = child.stderr.take();
    // Read as it goes: a child writing more than the pipe holds would block.
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some((status, reader.join().unwrap_or_default())));
        }
        if started.elapsed() > limit {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// Does the conversion and exits if this process is a [`ChildProcess`] child;
/// otherwise returns. Call it first thing in `main`.
pub fn run_child_if_asked() {
    let mut args = env::args_os().skip(1);
    let converter: &dyn Converter = match args.next() {
        Some(arg) if arg == CHILD_ARG => &InProcess,
        Some(arg) if arg == CHILD_ARG_AZW3 => &EpubToAzw3,
        _ => return,
    };
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: {CHILD_ARG}|{CHILD_ARG_AZW3} INPUT OUTPUT");
        process::exit(EXIT_FAILED);
    };
    match converter.convert(Path::new(&input), Path::new(&output)) {
        Ok(()) => process::exit(0),
        Err(Error::DrmProtected(_)) => process::exit(EXIT_DRM),
        Err(Error::Amazon { message, .. }) => {
            eprintln!("{message}");
            process::exit(EXIT_FAILED);
        }
        Err(e) => {
            eprintln!("{e}");
            process::exit(EXIT_FAILED);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_converter_that_never_finishes_is_stopped() {
        // Runs `sh -c "exec sleep 60" OUTPUT`.
        let converter = ChildProcess {
            exe: "/bin/sh".into(),
            arg: "-c",
            time_limit: Duration::from_millis(100),
        };
        let error = converter
            .convert(Path::new("exec sleep 60"), Path::new("never-written.epub"))
            .unwrap_err();
        assert!(error.to_string().contains("took too long"), "{error}");
    }
}
