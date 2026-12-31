//! PDFs are read in a child process. A small, hostile one can make the
//! renderer crash, loop or use gigabytes, and release builds abort on a
//! panic: any of those would take the whole app with it.
//!
//! The app and the CLI call [`run_child_if_asked`] first thing in `main`,
//! which also tells [`crate::pdf_to_cbz`] that this program can be the child.
//! Without that call, as in tests, the PDF is read in this process.

use std::env;
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::convert::Converted;
use crate::entries::{SkipReason, Skipped};
use crate::error::{Error, Result, io};
use crate::pdf;

/// First argument that turns the current program into a PDF reader.
const CHILD_ARG: &str = "--parallax-pdf-to-cbz";
const EXIT_MEMORY: i32 = 5;
/// How long the child may go without finishing another batch of pages. A
/// limit on the whole book would refuse very long ones.
const STALL: Duration = Duration::from_mins(10);

/// This program, once it has said it can be the child.
static HOST: OnceLock<PathBuf> = OnceLock::new();

/// Sets the child's memory limit, in megabytes, for a PDF that needs more
/// than usual.
const MEMORY_VARIABLE: &str = "PARALLAX_PDF_MEMORY_MB";

/// The memory the child may hold while reading a PDF of `size` bytes: room
/// for the file and a copy, and for every thread drawing the largest page.
fn memory_limit(size: u64) -> u64 {
    if let Some(mb) = env::var(MEMORY_VARIABLE)
        .ok()
        .and_then(|mb| mb.parse::<u64>().ok())
    {
        return mb.saturating_mul(1 << 20);
    }
    let threads = rayon::current_num_threads() as u64;
    (2 << 30) + 2 * size + threads * (384 << 20)
}

#[derive(Serialize, Deserialize)]
enum Report {
    Done {
        pages: usize,
        comic_info: bool,
        unreadable: Vec<String>,
    },
    Failed {
        kind: Failure,
        /// Whether it's about the file being written rather than the PDF.
        output: bool,
        message: String,
    },
}

#[derive(Serialize, Deserialize)]
enum Failure {
    Io,
    Damaged,
    Encrypted,
    NoPages,
    TooManyPages(usize),
}

impl Report {
    fn of(result: Result<Converted>, dest: &Path) -> Self {
        let failed = |kind, path: PathBuf, message: String| Self::Failed {
            kind,
            output: path == dest || Some(path.as_path()) == dest.parent(),
            message,
        };
        match result {
            Ok(done) => Self::Done {
                pages: done.pages,
                comic_info: done.comic_info,
                unreadable: done.skipped.into_iter().map(|s| s.name).collect(),
            },
            Err(Error::Io { path, source }) => failed(Failure::Io, path, source.to_string()),
            Err(Error::Damaged { path, message }) => failed(Failure::Damaged, path, message),
            Err(Error::Encrypted(path)) => failed(Failure::Encrypted, path, String::new()),
            Err(Error::NoPages(path)) => failed(Failure::NoPages, path, String::new()),
            Err(Error::TooManyEntries { path, limit }) => {
                failed(Failure::TooManyPages(limit), path, String::new())
            }
            // Reading a PDF gives no other errors.
            Err(other) => failed(Failure::Damaged, PathBuf::new(), other.to_string()),
        }
    }

    fn into_result(self, src: &Path, dest: &Path) -> Result<Converted> {
        match self {
            Self::Done {
                pages,
                comic_info,
                unreadable,
            } => Ok(Converted {
                pages,
                comic_info,
                skipped: unreadable
                    .into_iter()
                    .map(|name| Skipped {
                        name,
                        reason: SkipReason::Unreadable,
                    })
                    .collect(),
            }),
            Self::Failed {
                kind,
                output,
                message,
            } => {
                let path = if output { dest } else { src }.to_path_buf();
                Err(match kind {
                    Failure::Io => Error::Io {
                        path,
                        source: std::io::Error::other(message),
                    },
                    Failure::Damaged => Error::Damaged { path, message },
                    Failure::Encrypted => Error::Encrypted(path),
                    Failure::NoPages => Error::NoPages(path),
                    Failure::TooManyPages(limit) => Error::TooManyEntries { path, limit },
                })
            }
        }
    }
}

/// Reads a PDF and exits if this process was started to do that; otherwise
/// returns, and later PDFs are read in a child of this program. Call it first
/// thing in `main`.
pub fn run_child_if_asked() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != CHILD_ARG) {
        if let Ok(exe) = env::current_exe() {
            let _ = HOST.set(exe);
        }
        return;
    }
    let (Some(src), Some(dest), limit) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: {CHILD_ARG} INPUT OUTPUT MEMORY_BYTES");
        process::exit(2);
    };
    if let Some(limit) = limit.and_then(|l| l.to_str()?.parse().ok()) {
        stop_past(limit);
    }
    let (src, dest) = (PathBuf::from(src), PathBuf::from(dest));
    let result = pdf::convert_here(&src, &dest, &|| println!("batch"));
    match serde_json::to_string(&Report::of(result, &dest)) {
        Ok(report) => println!("result {report}"),
        Err(e) => eprintln!("{e}"),
    }
    process::exit(0);
}

/// Ends this process once it holds more than `limit` bytes of memory.
fn stop_past(limit: u64) {
    thread::spawn(move || {
        loop {
            if memory_stats::memory_stats().is_some_and(|m| m.physical_mem as u64 > limit) {
                process::exit(EXIT_MEMORY);
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
}

/// The child process to read PDFs in, if this program can be one.
pub(crate) fn host() -> Option<Child> {
    HOST.get().map(|exe| Child {
        exe: exe.clone(),
        arg: CHILD_ARG.into(),
        stall: STALL,
    })
}

pub(crate) struct Child {
    exe: PathBuf,
    arg: OsString,
    stall: Duration,
}

impl Child {
    pub(crate) fn convert(&self, src: &Path, dest: &Path) -> Result<Converted> {
        let dir = dest
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // The child writes in a folder of its own, so that one that is stopped
        // leaves nothing behind.
        let work = tempfile::tempdir_in(dir).map_err(io(dir))?;
        let made = work.path().join("pages.cbz");
        // A missing file is for the child to report.
        let size = std::fs::metadata(src).map_or(0, |m| m.len());

        let mut command = Command::new(&self.exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .arg(&self.arg)
            .arg(src)
            .arg(&made)
            .arg(memory_limit(size).to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(io(&self.exe))?;
        let pipe = child.stdout.take();
        let (lines, received) = mpsc::channel();
        thread::spawn(move || {
            for line in pipe
                .into_iter()
                .flat_map(|p| BufReader::new(p).lines().map_while(std::io::Result::ok))
            {
                if lines.send(line).is_err() {
                    break;
                }
            }
        });

        let damaged = |message: String| Error::Damaged {
            path: src.to_path_buf(),
            message,
        };
        let mut report = None;
        loop {
            match received.recv_timeout(self.stall) {
                Ok(line) => {
                    if let Some(json) = line.strip_prefix("result ") {
                        report = serde_json::from_str::<Report>(json).ok();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(damaged("reading its pages took too long".into()));
                }
            }
        }
        let status = child.wait().map_err(io(&self.exe))?;
        match report {
            Some(report) if status.success() => {
                let done = report.into_result(src, dest)?;
                std::fs::rename(&made, dest).map_err(io(dest))?;
                Ok(done)
            }
            _ if status.code() == Some(EXIT_MEMORY) => {
                Err(damaged("reading its pages needed too much memory".into()))
            }
            _ => Err(damaged(format!("the PDF reader crashed ({status})"))),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The error from running `sh -c script` in the child's place.
    fn error(script: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let sh = Child {
            exe: "/bin/sh".into(),
            arg: "-c".into(),
            stall: Duration::from_millis(500),
        };
        // The script is passed where the PDF's path would be.
        let result = sh.convert(Path::new(script), &dir.path().join("out.cbz"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        result.unwrap_err().to_string()
    }

    #[test]
    fn a_reader_that_stops_making_progress_is_stopped() {
        assert!(error("exec sleep 60").contains("took too long"));
    }

    #[test]
    fn a_reader_that_crashes_or_runs_out_of_memory_is_an_error() {
        assert!(error("kill -ABRT $$").contains("crashed"));
        assert!(error("exit 5").contains("too much memory"));
    }
}
