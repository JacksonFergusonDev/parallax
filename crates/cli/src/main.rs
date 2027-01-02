//! `parallax-cli`: a developer CLI that exercises the core crates end to end without
//! the desktop UI. Device commands are read-only unless their help says they
//! write; database writes go through the backed-up write session.
//! `library` commands share the desktop app's library and backups.

mod devices;
mod epub_info;
mod goodreads;
mod kindle;
mod kobo;
mod library;
mod output;
mod paths;
mod send;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::output::Output;

#[derive(Parser)]
#[command(
    name = "parallax-cli",
    version,
    about = "Manage your Parallax library, Kobo and Kindle from the terminal"
)]
struct Cli {
    /// Print JSON instead of a table.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List connected e-readers.
    Devices {
        /// Directory to scan for mounted volumes (default: this computer's mounted volumes).
        #[arg(long)]
        volumes: Option<PathBuf>,
    },
    /// Kobo commands.
    #[command(subcommand)]
    Kobo(kobo::KoboCommand),
    /// Kindle commands, for Kindles on a drive or over MTP.
    #[command(subcommand)]
    Kindle(kindle::KindleCommand),
    /// Show an EPUB's metadata and cover details.
    EpubInfo { file: PathBuf },
    /// Convert EPUBs to KEPUB, copy them to the Kobo and eject it. Writes files.
    Send(send::SendArgs),
    /// The local library (shared with the desktop app).
    Library {
        /// Library folder (default: the desktop app's).
        #[arg(long, global = true)]
        library: Option<PathBuf>,
        #[command(subcommand)]
        command: library::LibraryCommand,
    },
    /// Goodreads library exports (the CSV from My Books › Import and export).
    Goodreads {
        /// Library folder (default: the desktop app's).
        #[arg(long, global = true)]
        library: Option<PathBuf>,
        #[command(subcommand)]
        command: goodreads::GoodreadsCommand,
    },
}

fn main() -> Result<()> {
    parallax_convert::amazon::run_child_if_asked();
    parallax_comic::run_child_if_asked();
    let Cli { json, command } = Cli::parse();
    let output = if json { Output::Json } else { Output::Text };
    if output.is_json() {
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
    }
    match command {
        Command::Devices { volumes } => devices::run(volumes.as_deref(), output),
        Command::Kobo(command) => kobo::run(command, output),
        Command::Kindle(command) => kindle::run(command, output),
        Command::EpubInfo { file } => epub_info::run(&file, output),
        Command::Send(args) => send::run(&args, output),
        Command::Library { library, command } => library::run(library, command, output),
        Command::Goodreads { library, command } => goodreads::run(library, command, output),
    }
}
