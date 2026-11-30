//! Ebook conversion. KEPUB comes from kepubify, run as a sidecar binary, and
//! Amazon formats become EPUB through [`amazon`]; [`ToKepub`] chains the two.
//! The [`Converter`] trait keeps callers independent of both so a native
//! implementation can replace them later.

pub mod amazon;

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("kepubify binary not found (looked in: {0})")]
    NotFound(String),
    #[error("could not run kepubify: {0}")]
    Spawn(std::io::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("kepubify failed to convert {input}: {message}")]
    Failed { input: PathBuf, message: String },
    #[error("{} is DRM-protected", .0.display())]
    DrmProtected(PathBuf),
    #[error("could not convert {input}: {message}", input = input.display())]
    Amazon { input: PathBuf, message: String },
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Converter {
    /// Converts `input` and writes the result to `output`, which must not exist.
    fn convert(&self, input: &Path, output: &Path) -> Result<()>;

    /// Converts a fixed-layout EPUB without inserting a dummy title page.
    fn convert_fixed_layout(&self, input: &Path, output: &Path) -> Result<()> {
        self.convert(input, output)
    }
}

/// Environment variable that overrides where kepubify is found.
pub const KEPUBIFY_ENV: &str = "PARALLAX_KEPUBIFY";

/// Changes kepubify makes to reflowable books, as calibre's KoboTouch driver
/// and kepubify offer them. The default changes nothing beyond the KEPUB
/// conversion itself. Fixed-layout books (prepared comics) ignore these.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KepubOptions {
    /// `Some(true)` forces hyphenation on, `Some(false)` off; `None` leaves
    /// it to the book and the Kobo.
    pub hyphenate: Option<bool>,
    /// Curly quotes, dashes and ellipses in place of straight ones.
    pub smarten_punctuation: bool,
    /// Works around firmware bugs when reading in full screen.
    pub fullscreen_fixes: bool,
    /// Extra CSS added to every book, like calibre's `kobo_extra.css`.
    pub css: Option<String>,
}

impl KepubOptions {
    /// The kepubify arguments these options add.
    pub fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        match self.hyphenate {
            Some(true) => args.push("--hyphenate".to_owned()),
            Some(false) => args.push("--no-hyphenate".to_owned()),
            None => {}
        }
        if self.smarten_punctuation {
            args.push("--smarten-punctuation".to_owned());
        }
        if self.fullscreen_fixes {
            args.push("--fullscreen-reading-fixes".to_owned());
        }
        if let Some(css) = self.css.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            args.push("--css".to_owned());
            args.push(css.to_owned());
        }
        args
    }
}

#[derive(Debug, Clone)]
pub struct Kepubify {
    binary: PathBuf,
    options: KepubOptions,
}

impl Kepubify {
    pub fn new(binary: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            options: KepubOptions::default(),
        }
    }

    /// This converter with `options` applied to reflowable books.
    #[must_use]
    pub fn with_options(mut self, options: KepubOptions) -> Self {
        self.options = options;
        self
    }

    /// Finds kepubify: `$PARALLAX_KEPUBIFY`, then next to the running executable
    /// (where Tauri places sidecars, both in bundles and in `target/`), then
    /// the repo's downloaded sidecar for development builds, then `PATH`.
    pub fn locate() -> Result<Self> {
        let bin_name = format!("kepubify{}", env::consts::EXE_SUFFIX);
        let mut candidates = Vec::new();
        if let Some(path) = env::var_os(KEPUBIFY_ENV).or_else(|| env::var_os("ERC_KEPUBIFY")) {
            candidates.push(PathBuf::from(path));
        }
        if let Some(dir) = env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
        {
            candidates.push(dir.join(&bin_name));
        }
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/src-tauri/binaries")
                .join(format!(
                    "kepubify-{}{}",
                    target_triple(),
                    env::consts::EXE_SUFFIX
                )),
        );
        if let Some(found) = candidates.iter().find(|p| p.is_file()) {
            return Ok(Self::new(found));
        }
        if let Some(path_var) = env::var_os("PATH")
            && let Some(found) = find_in_path(&path_var, &bin_name)
        {
            return Ok(Self::new(found));
        }
        let mut looked: Vec<String> = candidates.iter().map(|p| p.display().to_string()).collect();
        looked.push(format!("{bin_name} on PATH"));
        Err(Error::NotFound(looked.join(", ")))
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }
    fn run(&self, input: &Path, output: &Path, fixed_layout: bool) -> Result<()> {
        let mut command = Command::new(&self.binary);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        if fixed_layout {
            command.arg("--no-add-dummy-titlepage");
        } else {
            command.args(self.options.args());
        }
        let out = command
            .arg("--output")
            .arg(output)
            .arg(input)
            .output()
            .map_err(Error::Spawn)?;
        // kepubify reports per-file errors in its summary and may still exit 0,
        // so the output file existing is the real success signal.
        if out.status.success() && output.is_file() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let message = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|l| l.to_lowercase().contains("error"))
            .collect::<Vec<_>>()
            .join("; ");
        Err(Error::Failed {
            input: input.to_path_buf(),
            message: if message.is_empty() {
                format!("exit status {}", out.status)
            } else {
                message
            },
        })
    }
}

impl Converter for Kepubify {
    fn convert(&self, input: &Path, output: &Path) -> Result<()> {
        self.run(input, output, false)
    }

    fn convert_fixed_layout(&self, input: &Path, output: &Path) -> Result<()> {
        self.run(input, output, true)
    }
}

/// Any book to KEPUB: Amazon formats go through EPUB first, as kepubify only
/// reads EPUB.
pub struct ToKepub {
    amazon: Box<dyn Converter>,
    kepub: Box<dyn Converter>,
}

impl ToKepub {
    pub fn new(amazon: impl Converter + 'static, kepub: impl Converter + 'static) -> Self {
        Self {
            amazon: Box::new(amazon),
            kepub: Box::new(kepub),
        }
    }

    /// The real converters: kepubify, and boko in a child of this executable.
    pub fn locate() -> Result<Self> {
        Self::locate_with(KepubOptions::default())
    }

    /// [`Self::locate`], with kepubify making `options`' changes.
    pub fn locate_with(options: KepubOptions) -> Result<Self> {
        Ok(Self::new(
            amazon::ChildProcess::current()?,
            Kepubify::locate()?.with_options(options),
        ))
    }
}

impl Converter for ToKepub {
    fn convert(&self, input: &Path, output: &Path) -> Result<()> {
        if amazon::sniff(input)?.is_none() {
            return self.kepub.convert(input, output);
        }
        let workdir = tempfile::tempdir()?;
        let epub = workdir.path().join("book.epub");
        self.amazon.convert(input, &epub)?;
        self.kepub.convert(&epub, output)
    }

    fn convert_fixed_layout(&self, input: &Path, output: &Path) -> Result<()> {
        self.kepub.convert_fixed_layout(input, output)
    }
}

fn find_in_path(path_var: &std::ffi::OsStr, name: &str) -> Option<PathBuf> {
    env::split_paths(path_var)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn target_triple() -> &'static str {
    match (env::consts::ARCH, env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_add_no_arguments() {
        assert!(KepubOptions::default().args().is_empty());
    }

    #[test]
    fn options_become_kepubify_arguments() {
        let options = KepubOptions {
            hyphenate: Some(false),
            smarten_punctuation: true,
            fullscreen_fixes: true,
            css: Some("  p { text-indent: 1em }  ".to_owned()),
        };
        assert_eq!(
            options.args(),
            [
                "--no-hyphenate",
                "--smarten-punctuation",
                "--fullscreen-reading-fixes",
                "--css",
                "p { text-indent: 1em }",
            ]
        );
        let blank = KepubOptions {
            hyphenate: Some(true),
            css: Some("   ".to_owned()),
            ..KepubOptions::default()
        };
        assert_eq!(blank.args(), ["--hyphenate"]);
    }

    #[test]
    fn finds_kepubify_on_path() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let bin_name = format!("kepubify{}", env::consts::EXE_SUFFIX);
        let expected = second.path().join(&bin_name);
        std::fs::write(&expected, b"").unwrap();
        let path_var = env::join_paths([first.path(), second.path()]).unwrap();
        assert_eq!(find_in_path(&path_var, &bin_name), Some(expected));
        assert_eq!(find_in_path(first.path().as_os_str(), &bin_name), None);
    }
}
