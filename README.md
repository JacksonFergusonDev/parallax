<!-- rumdl-disable MD033 MD041 -->
<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme-light.svg">
  <img alt="Parallax" src="assets/readme-light.svg" width="400">
</picture>

**A desktop library for reading books and comics and organising them on a Kobo or Kindle.**

[![Latest version](https://img.shields.io/github/v/release/JacksonFergusonDev/parallax?style=flat-square&label=version&labelColor=0f172a&color=f5c568)](https://github.com/JacksonFergusonDev/parallax/releases/latest) ![macOS | Linux | Windows](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-f5c568?style=flat-square&labelColor=0f172a) [![CI](https://img.shields.io/github/actions/workflow/status/JacksonFergusonDev/parallax/ci.yml?branch=main&style=flat-square&labelColor=0f172a)](https://github.com/JacksonFergusonDev/parallax/actions/workflows/ci.yml) [![Rust](https://img.shields.io/badge/built_with-Rust-f5c568?style=flat-square&labelColor=0f172a&logo=rust&logoColor=white)](https://www.rust-lang.org/) [![Tauri](https://img.shields.io/badge/desktop-Tauri-f5c568?style=flat-square&labelColor=0f172a&logo=tauri&logoColor=white)](https://tauri.app/) [![GPLv3](https://img.shields.io/badge/license-GPLv3-f5c568?style=flat-square&labelColor=0f172a)](LICENSE)

| [Using Parallax](#using-it) | [Download](https://parallax.jacksonferguson.me/download/) | [Device support](docs/device-support.md) | [Development](#development) |

</div>
<!-- rumdl-enable MD033 MD041 -->

## Overview

Import books, improve their metadata and covers, convert them to KEPUB, and manage the Kobo’s own collections. You can import DRM-free Kindle-format books, and send books to a Kindle by cable or email. Kindle support is new and [hasn't been tested on a Kindle yet](docs/device-support.md#kindle).

Licensed under GPLv3. Device logic is ported from [calibre](https://calibre-ebook.com)'s Kobo, Kindle and MTP drivers; EPUB to KEPUB conversion uses [kepubify](https://pgaskin.net/kepubify/), Amazon formats are read and written with [boko](https://github.com/zacharydenton/boko), Kindles that don't appear as a drive are reached with [mtp-rs](https://github.com/vdavid/mtp-rs), and the bundled offline English dictionary uses [Princeton WordNet 3.1](https://wordnet.princeton.edu/) under the [Princeton WordNet License](app/src-tauri/licenses/WordNet-3.1.txt).

## Installing it

Download the desktop app from [parallax.jacksonferguson.me](https://parallax.jacksonferguson.me), which also lists every earlier version:

- **macOS:** universal `.dmg` for Apple silicon and Intel Macs.
- **Windows:** x64 and arm64 NSIS installers.
- **Linux:** x64 and arm64 AppImage and `.deb` packages for Ubuntu 24.04 or newer. Other distributions need compatible system libraries.

Parallax checks for new versions itself and installs one only when you say so (**Parallax › Check for Updates…** on macOS, or **Help › Check for Updates…** on Windows and Linux). In **Settings › General** you can turn automatic checks off, or have new versions download in the background so updating only needs a restart.

The command-line companion (`parallax-cli`) is available as prebuilt archives for macOS, Linux, and Windows (each bundling `kepubify`) on [GitHub Releases](https://github.com/JacksonFergusonDev/parallax/releases/latest), via Homebrew on macOS:

```bash
brew install jacksonfergusondev/tap/parallax-cli
```

via `cargo binstall` on macOS, Linux, and Windows (install `kepubify` separately to send books to a Kobo):

```bash
cargo binstall --git https://github.com/JacksonFergusonDev/parallax parallax-cli
```

or built from source with Cargo (sending books then needs `kepubify` on your `PATH`):

```bash
cargo install --locked --git https://github.com/JacksonFergusonDev/parallax parallax-cli
```

## Using it

Shortcuts below use `⌘` on macOS and `Ctrl` on Windows and Linux (for example, `⌘O` / `Ctrl+O`).

1. Drop EPUBs, DRM-free Kindle books (AZW3, MOBI, AZW, PRC, KFX), comic archives (CBZ, CB7), PDF comics, or ZIP and 7z bundles of books onto the window (or **Add Books…**, `⌘O` / `Ctrl+O`). Bundles can contain folders of books. Edit title, authors, series, tags and cover in the side panel. Parallax leaves the original files untouched.
2. Connect your Kobo by USB and tap **Connect** on its screen.
3. Select books and **Send to Kobo**, optionally straight into a collection. Then **Eject Kobo** and unplug it so it imports them.
4. **Read** in the side panel opens a book in its own window and remembers where you stopped. **Search** (`⌘F` / `Ctrl+F`) finds a word or line in it. Select text (or press `H` to select from the keyboard) to highlight it, add a note, or choose **Define** to look up a word offline. Highlights are listed under the pen button with **Copy all**, and with every other book's under **Reading → Highlights**, where you can search and export them. Click or press Enter on an illustration or map to zoom and pan it in the lightbox. Footnotes open over the page; the footer estimates remaining time and pages for the chapter and book; **Back** (`⌘[` / `Ctrl+[`) returns after a jump; the speaker button reads aloud; **Aa** sets theme, size, pages or scrolling, line length, margins and spacing. Books are shown with their scripts blocked and no internet access.
5. The **On Kobo** tab (`⌘2` / `Ctrl+2`) shows what's on the device, with reading progress, and lets you manage collections, remove books, and turn folders into collections.
6. With a Kindle, connect it by USB and unlock it, then **Send to Kindle**. Or set up Send to Kindle by email in **Settings › Kindle** and choose **Email to Kindle**, which needs no cable. See [Kindle](docs/device-support.md#kindle) for what works.

Choose **Library tools › Add comic folder** to bundle pages or chapter archives as a volume. The comic reader supports spreads, vertical scroll, zoom and bookmarks. Parallax prepares comic pages for the Kobo screen when sending. See [device support](docs/device-support.md) for hardware verification and compatibility.

Every change to the Kobo's database is backed up first, compressed, in your app data folder:

- **macOS:** `~/Library/Application Support/dev.parallax.app/device-backups/`
- **Linux:** `~/.local/share/dev.parallax.app/device-backups/`
- **Windows:** `%APPDATA%\dev.parallax.app\device-backups\`

Removed books are held on your computer for 30 days, and the library is saved before removals and bulk changes. **Revert changes…**, in both the Library and On Kobo tabs, lists these points by time and goes back to one. How things are now is saved first, so a revert can be undone too.

When upgrading, Parallax moves the existing library and backups into the new app data folder if it does not already exist. Existing Kobo history stays readable and moves to `.parallax` the next time Parallax records a change.

## Development

Requires Rust (stable), Node and pnpm, [just](https://github.com/casey/just), and [uv](https://docs.astral.sh/uv/).

Platform-specific prerequisites:

- **Linux:** install the Tauri development libraries (`sudo apt-get install libwebkit2gtk-4.1-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev`).

Run `just sync` to set up the checkout and `prek install` to enable the Git hooks. Commits run formatting and quick checks on changed files. Pushes run the slower builds, linters, type checks and tests. Run `just sync` after changing dependencies so the push hooks can verify the pnpm lockfiles offline.

```bash
just          # list available recipes
just sync     # native kepubify sidecar and locked UI dependencies
just bindings # TypeScript types from the Rust commands, after changing one
just dev      # run the app with hot reload
just dev-optimized # build and run it as a release behaves (slower to build, no hot reload)
just check-scripts # Python formatting, lint, types and tests
just ci       # run the local formatting, lint, type and test suite on demand
just test-fat # extra tests that mount FAT32 disk images (macOS only)
just test-reader # reader and Settings in a real WebView (opens windows)
just build    # app bundle for this platform (.app, AppImage/.deb, or NSIS)
```

The Python project and lockfile live in `scripts/`. uv selects Python 3.12 and installs the locked Ruff, mypy and pytest tools for `just check-scripts`. The Core ML converter uses a separate environment and is installed only when the model needs to be built.

Run `uv run --directory scripts --locked python make_reader_fixtures.py` to regenerate the reader EPUBs. Run `uv run --directory scripts --locked python make_amazon_fixtures.py` with calibre's `ebook-convert` on your PATH to regenerate the Amazon-format books. Both commands write into `tests/fixtures/`.

CI builds and tests the frontend, scripts, and site on Ubuntu. Native Rust checks, tests, and desktop/CLI builds run across all six targets: macOS arm64 and x64, Linux x64 and arm64, and Windows x64 and arm64. Desktop WebView E2E tests exercise the production reader, Settings, menus, and comics on macOS WKWebView (split across two parallel Apple silicon jobs), Linux WebKitGTK, and Windows WebView2. Locally, `just test-reader` runs all 17 cases. The manual **Portability** workflow in the Actions tab runs the Linux and Windows native matrix on its own when needed. The Kobo tests use fixtures and temporary directories.

`just dev` checks the dev ports (1420 and 1421) and Vite's project lock before starting. If another server is running, choose a free alternate port (1422, 1424, 1426 or 1428) to leave it running, stop the conflicting processes after confirming their identities, or quit. Without a terminal, the launcher uses the first free alternate port. If a port is taken during startup, the launcher still asks before stopping its listener.

`parallax-cli` is a command-line companion for scripting: `cargo run -p parallax-cli -- --help`. It shares the desktop app’s library and core operations.

The CLI uses `comfy-table` for device, book, collection, cover, rule and transfer-result tables; `console` for coloured status labels; and `indicatif` for transfer, Kobo-import and metadata-lookup progress bars on stderr. Redirected output uses plain tables and progress logs. Set `NO_COLOR=1` to disable colours. With `--json`, every command prints only JSON on stdout, without styling or progress.

```bash
cargo run -p parallax-cli -- library ls
cargo run -p parallax-cli -- library ls --json
cargo run -p parallax-cli -- library enhance  # preview metadata proposals
```

The site lives in `site/` (`just site` runs it, `just check-site` checks it). See [releasing](engineering/releasing.md) for cutting a release. See the [engineering index](engineering/README.md) for the design system, architecture decisions, and hardware verification. The [maintainer handoff](PROGRESS.md) tracks current work and release checks.

### README branding

Install Inkscape and the Space Grotesk font (including Bold), then run `scripts/build-readme-logos.sh` after editing the SVGs in `branding/`. Commit the regenerated `assets/readme-light.svg` and `assets/readme-dark.svg` with the sources. Inkscape converts the wordmark to paths so GitHub can display it without the font.

## Cover upscaling

"Upscale cover…" enlarges a cover and removes compression noise in under a second, using [realesr-general-x4v3](https://github.com/xinntao/Real-ESRGAN) from Real-ESRGAN by Xintao Wang and others, under the [BSD 3-Clause license](app/src-tauri/licenses/Real-ESRGAN.txt). When a cover needs more, "Try detailed model" runs it through [4xBHI_dat2_real](https://huggingface.co/Phips/4xBHI_dat2_real) by Philip Hofmann, used under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), which can take up to a minute. Both are converted to Core ML at half precision with a fixed tile size. Every result is reviewed before and after, and nothing changes until it's kept. It's offered for covers under 1680 pixels tall, needs macOS 15 or later, and is hidden on Linux and Windows.

The models aren't in the repository. `just upscale-model` builds them on Apple Silicon from the pinned upstream weights (about five minutes and 9 GB of memory, once), and `just build`, `just dev` and `just dev-optimized` run that for you. The app hides the feature when either model is missing.
