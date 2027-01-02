# Architecture

Parallax is a Rust workspace with two front ends, the desktop app and `parallax-cli`, over the same library and device code. This page says what each part is for, what it may depend on and where new code goes. Tests check the rules, as [described at the end](#how-the-rules-are-checked).

## Layers

Each layer uses the ones below it. A few crates also use others in their own layer, as [the table](#crates) says.

1. **Front ends:** the Tauri app (`app/src-tauri`), which the windows in `app/src` call, and the CLI (`crates/cli`). They turn commands into calls and results into something to show.
2. **Workflows:** `parallax-core` combines the library, devices, conversion and online sources. What both front ends do belongs here, so they can't drift apart.
3. **Library and devices:** `parallax-library` owns your books. `parallax-device-kobo` and `parallax-device-kindle` own what's on each reader. Neither side knows about the other, so each can be built and tested alone; the words they have in common are in `parallax-types`. `parallax-search` keeps its index beside the library.
4. **Formats and sources:** EPUB, comics, conversion, metadata, covers and other building blocks.

There's no common device interface. A Kobo is a drive with a database that Parallax edits, while a Kindle keeps its records to itself and may not even be a drive. Code that takes either one matches on which it is.

## Crates

What a crate may depend on among the workspace's own, leaving out dev-dependencies. The test reads this table, so changing it changes the rule.

| Crate | Purpose | May depend on |
| --- | --- | --- |
| `parallax-paths` | SQLite file URIs and file names that are safe on Windows | None |
| `parallax-testkit` | Feeds damaged files to parsers in tests | None |
| `parallax-types` | The vocabulary crates share: book ids, file hashes, serials, paths and content ids, ISBNs, times, reading status, annotation and device kinds, metadata sources, contributor roles and comic catalogues | None |
| `parallax-device` | Types both kinds of device share, and finding mounted volumes | `parallax-types` |
| `parallax-dictionary` | The reader's offline dictionary | None |
| `parallax-epub` | Reading EPUBs and making small edits to them | `parallax-types` |
| `parallax-metadata` | Looking up series, genres and other details online | `parallax-types` |
| `parallax-upscale` | Enlarging covers with Core ML | None |
| `parallax-convert` | Amazon formats to EPUB, and EPUB to KEPUB | None |
| `parallax-comic` | Comic archives, PDF comics and preparing pages for a screen | `parallax-convert` |
| `parallax-covers` | Searching for covers online | `parallax-metadata`, `parallax-types` |
| `parallax-device-kobo` | Finding Kobos, and reading and changing their database and files | `parallax-device`, `parallax-paths`, `parallax-types` |
| `parallax-device-kindle` | Finding Kindles on a drive or over MTP, and their files | `parallax-device`, `parallax-paths`, `parallax-types` |
| `parallax-library` | The managed books and their SQLite catalogue | `parallax-comic`, `parallax-epub`, `parallax-types` |
| `parallax-search` | Searching inside the library's books | `parallax-epub`, `parallax-library` |
| `parallax-core` | Workflows for the app and the CLI | `parallax-comic`, `parallax-convert`, `parallax-covers`, `parallax-device`, `parallax-device-kindle`, `parallax-device-kobo`, `parallax-epub`, `parallax-library`, `parallax-metadata`, `parallax-paths`, `parallax-search`, `parallax-types` |
| `parallax-cli` | The command line | `parallax-comic`, `parallax-convert`, `parallax-core`, `parallax-covers`, `parallax-device`, `parallax-device-kindle`, `parallax-device-kobo`, `parallax-epub`, `parallax-library`, `parallax-search`, `parallax-upscale` |
| `parallax-app` | The desktop app | `parallax-comic`, `parallax-convert`, `parallax-core`, `parallax-covers`, `parallax-device`, `parallax-device-kindle`, `parallax-device-kobo`, `parallax-dictionary`, `parallax-epub`, `parallax-library`, `parallax-metadata`, `parallax-search`, `parallax-upscale` |

## Workflows in `parallax-core`

- **`kobo`** has what only a Kobo does: connecting, sending, collections, rules, reading places, stats and upkeep.
- **`kindle`** has sending, importing, progress and highlights for Kindles, and Send to Kindle email.
- **Neutral modules for devices** hold what the two share: `transfer` (a batch of books, its progress and errors), `device_books` (what's on a device) and `comics` (preparing pages for a screen).
- **Library features** are the rest, such as `calibre`, `goodreads`, `enhance`, `export`, `highlights` and `tune_up`. `settings` is the one list of settings, with what each may hold and what it reads as.

`kobo` and `kindle` never import each other, and no other module imports either, so adding to one can't affect the other. Modules don't import each other in a circle.

A library feature may still read a Kobo through `parallax-device-kobo`, as `duplicates` and `enhance` do. Once it needs a Kobo workflow, that part belongs in `kobo`. Tidying genres is split this way: `genres` names and renames tags, and `kobo::genres` adds the Kobo's collections.

## Library, books and locks

The library is one SQLite connection, so nothing slow may run while holding it. Long work in core takes a [`LibraryHandle`](../crates/library/src/handle.rs) and borrows the library for short steps. Anything can change between two steps, which is why:

- **A book is a `BookKey`, not a bare id,** when it's carried to a later step. The key also has the file's hash, so a different book under that id isn't taken for it. See [`source.rs`](../crates/library/src/source.rs).
- **A hold keeps a book's files in place** while something reads them. Removing books and going back to a snapshot wait for it. See [`holds.rs`](../crates/library/src/holds.rs).

In the app, commands share the library through `SharedLibrary` and open devices only through `Devices` in `connected.rs`, which gives each device one operation at a time. [`shared_library.rs`](../app/src-tauri/src/shared_library.rs) documents the order to take locks in. Read it before adding a lock, or a command that uses both the library and a device.

## The desktop app's commands

`app/src-tauri/src/lib.rs` sets the app up and lists its commands, and nothing imports from it. The other modules go one way:

- **Shared modules**, such as `state`, `shared_library`, `connected`, `preferences` and `progress`, import only each other.
- **Features**, such as `transfers`, `covers` and `search`, hold commands and import only shared modules.
- **A few features build on others:** `menu` opens Settings, About and updates, `reader` uses `menu`, and `library` uses `reader` to close a removed book's window. `e2e`, compiled only for the WebView tests, drives the menu, readers and Settings.

Commands stay thin: take what's needed from the state, call core on a blocking thread and turn the error into a message.

## The CLI

`crates/cli/src/main.rs` parses the command line and hands over to a module for each command group. `kobo/` and `library/` are split again by subject. Each module holds its commands' arguments, what they do and how they print. `output.rs` has the shared tables, progress bars and JSON.

## The windows

`app/src` has four entry points, one for each kind of window: `main.tsx` (the library), `reader/main.ts`, `settings/main.tsx` and `about/main.tsx`.

- **`api/`** is the only way to Parallax's own commands and events. File dialogs and dropped files come from Tauri directly. `ipc.ts` alone calls commands and listens for events, and each feature has a module with its calls. `cached.ts` keeps what the library window has read, so the other windows never load it. See [app caching](app-caching.md).
- **`shell/`** is the library window itself: its regions, and the hooks that own its state. Only `App.tsx` imports it, and only `main.tsx` imports `App.tsx`.
- **`components/`** has views and dialogs. They get what they need from props and `api/`.
- **`design/`** has the theme and shared styles. The [design system](design-system.md) says where a style goes.
- **Files directly in `src/`** are mostly logic without markup, such as sorting and filtering, which is easy to test.
- **`dev/`** stands in for the Rust in a browser.

Files don't import each other in a circle. Type imports don't count, because they're gone once the app is built.

### Generated types

The types come from the Rust. `app/src/api/bindings.ts` lists each command with its arguments and answer, each event with its payload, the settings and the comic catalogues, generated by a test in `app/src-tauri/src/bindings.rs`. `cargo test` fails when it's out of date. After changing a command, an event or a type they use, run `just bindings`, which also runs the TypeScript check, and commit the file. A type a window sees needs `#[cfg_attr(feature = "bindings", derive(specta::Type))]` in a library crate, or `#[cfg_attr(test, derive(specta::Type))]` in the app. The `bindings` feature is only for tests, so specta is never part of a build. The browser mock is typed from the same file.

## Where new code goes

| You're adding | Put it in |
| --- | --- |
| Something the app and the CLI both do | `parallax-core`, then a thin command in each |
| A change to a Kobo's database | `parallax-device-kobo` behind its backed-up writer, called from `core::kobo` ([Kobo notes](device-notes.md)) |
| Something for Kindles | `parallax-device-kindle` for files and formats, `core::kindle` for the workflow |
| Something every device needs when sending | `core::transfer` or `core::comics` |
| A column or query on the library | `parallax-library`, in the module for that feature |
| An identifier, status, kind or saved name that crates on different sides use, such as the library and a device | `parallax-types`. Give an identifier its own type, with `int_id!` if it's a row's number, and make a fixed set of names an enum with `text_enum!`, whose stored text never changes |
| A saved or shown time | `Timestamp` in `parallax-types`, which keeps the text as written. A publication date or a year is text, as it may be partial |
| A setting | One key in the `settings!` list in `core::settings`, with a `text_enum!` for its values if there are only a few, `just bindings`, then its control in `app/src/settings/` |
| A command for a window | The feature's module in `app/src-tauri/src/`, the lists in `lib.rs` and `build.rs`, the window's file in `capabilities/`, `just bindings`, then a function in `app/src/api/` |
| A dialog or view | `app/src/components/`, with its stylesheet beside it |
| State that several parts of the library window share | A hook in `app/src/shell/`, used from `App.tsx` |
| A new crate | `crates/`, when something below core needs to share it. Add it to the table above |

## How the rules are checked

- [`scripts/tests/test_architecture.py`](../scripts/tests/test_architecture.py) checks the crate table, the modules of core and the app, where devices are opened, that no setting is read or saved by a literal name, and that specta stays out of builds. It reads manifests and source as text, so it takes under a second and sees code for every platform.
- [`app/src/boundaries.test.ts`](../app/src/boundaries.test.ts) checks the windows' imports with TypeScript's own parser.

Both run when you push a change that could break them, and in CI. To run them alone, use `uv run --directory scripts --locked pytest -q tests/test_architecture.py` and `pnpm --dir app test src/boundaries.test.ts`. A failure says what to do. If a rule no longer fits, change it here and in the test together.
