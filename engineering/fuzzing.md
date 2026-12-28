# Fuzzing the file parsers

Parallax opens files people download, so a damaged or hostile one must give an error or show less, never panic, hang, use runaway memory or write outside its folder. Release builds use `panic = "abort"`: a panic in the app closes it, and `catch_unwind` doesn't help.

## How it works

`crates/testkit` takes the valid fixtures and damages them: flipped bits, truncation, splices, lengths and offsets set to zero, the maximum and one off, repeated or missing sections, deeply nested XML and archives whose declared sizes lie. It runs on stable Rust with its own seeded generator, so the same seed gives the same inputs everywhere. It is not coverage-guided.

Each input runs on a thread with a 2 MB stack and counts as a failure if anything panics on any thread (even a panic that is caught, since release builds abort), if it runs past a time limit or if it grows the heap past a memory limit. Targets in one test binary take turns, so a failure belongs to the input that was running. A stack overflow or a failed allocation ends the whole process instead; the input is then in `target/fuzz/NAME-PID.last`.

Each crate's `tests/fuzz.rs` lists its targets. `cargo test` runs a short fixed-seed pass of each, and the long pass is ignored unless asked for.

## Running it

```sh
just fuzz                              # 60 seconds per format
just fuzz 600 -p parallax-epub         # one crate, longer
PARALLAX_FUZZ_SEED=7 just fuzz 600     # different inputs
```

`PARALLAX_FUZZ_ITERS`, `PARALLAX_FUZZ_TIMEOUT_MS` and `PARALLAX_FUZZ_MEMORY_MB` change the other limits. A failing input is saved as `target/fuzz/NAME-N.bin`. To run just that input again:

```sh
PARALLAX_FUZZ_REPLAY="$PWD/target/fuzz/azw3-0.bin" cargo test -p parallax-convert --test fuzz -- --ignored --exact long::azw3 --nocapture
```

When a run finds something, cut the input down to the smallest change that still fails, add it to the crate's regression tests (such as `hostile.rs`), check that the test fails, then fix the cause.

## Adding a format

1. Add a function to the crate's `tests/fuzz.rs` that takes `Limits`, builds a valid seed and calls `run` with a way to damage it and the code to test. Seeds must pass.
2. List it in `fuzz_targets!` with the number of inputs for the short pass. Keep the short passes of all crates together under about 30 seconds.
3. For a new crate, add `parallax-testkit` to its dev-dependencies and the crate to the `fuzz` recipe in the `justfile`.

## What is covered

| Crate | Targets |
| --- | --- |
| `device-kindle` | reading-position sidecars (KRDS), MOBI details, text and page numbers, clippings |
| `epub` | opening and inspecting books, editing and repairing them, reading positions, the text that search indexes |
| `comic` | CBZ, CB7, PDF, `ComicInfo.xml`, page names, page images |
| `convert` (and `vendor/boko`) | AZW3, old MOBI, combined MOBI, KFX, and EPUB to AZW3 |
| `core` | ZIP and 7z bundles, export manifests, Goodreads CSV, calibre databases (damaged files and hostile views/triggers/virtual tables) |
| `dictionary` | WordNet binary index decoding (`PDIC`) and morphological query lookup |

Not covered:

- CBR: Parallax refuses RAR files.
- Decoders from other projects (images, deflate, LZMA, PDF drawing) are only exercised as far as our damaged files reach into them.

## Recent fuzz campaign

On December 28, 2026, a multi-seed sweep (`PARALLAX_FUZZ_SEED` 1, 7 and 2026, 3 seconds per target across all 25 targets in all six parser crates) tested 851,317 mutated inputs in 3 minutes 56 seconds with zero failures.

## Child processes

Amazon conversion and PDF reading run in a child of the app or CLI, so a crash there is an error for that book alone. Everything else parses in the app's own process and has to be right on its own.

The Amazon converter is stopped after ten minutes. The PDF reader (`crates/comic/src/pdf_child.rs`) is stopped when ten minutes pass without it finishing another batch of 16 pages, or when its resident memory passes 2 GiB, plus 384 MiB for each CPU thread, plus twice the file's size. `PARALLAX_PDF_MEMORY_MB` sets the limit instead. Before drawing a page, it also inspects page instructions, Form XObjects (`/Subtype /Form`), `ExtGState` dash patterns and soft masks, and tiling patterns (`/PatternType 1`) with cycle detection and bounded recursion depth, leaving out pages that ask for more than ten million dashes, a cyclic/over-nested form graph, or a fax image more than 100,000 pixels wide.

Calibre imports (`crates/core/src/calibre.rs`) open `metadata.db` read-only and immutable, turn off trusted schema, triggers and views, enable SQLite defensive mode, verify in `sqlite_master` and `PRAGMA table_list` that every queried table is a real base table (never a view or virtual table), and attach a progress handler with step and wall-clock limits.

These limits have gaps:

- The child watches its own memory every 20 ms. That is not a limit the system enforces (which would need unsafe code on each platform), so one very fast allocation can overshoot, and memory the system has compressed or swapped isn't counted.
- Fuzz tests and other library users call the PDF reader in their own process.
