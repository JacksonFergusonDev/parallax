# Large libraries

How quick Parallax is with 1,000, 10,000 and 25,000 books, what was slow before December 25, 2026, and what's left. Run `just bench-library` and `just bench-ui` to measure again. Neither runs in CI: the tests there count rendered rows, queries and re-sorts instead of timing them.

## Method

`just bench-compare prepare` builds commit `ce22211` (before) and the working tree (after), noting what it built so that `run` refuses builds that no longer match, and `just bench-compare run` measures both and writes `target/bench/results.md`. It discards a warm-up round, takes five samples of each, alternating which of the two goes first, and records the load average before, between and after, so a disturbed run shows. Run it with nothing else working on the machine. `just bench-library` and `just bench-ui` measure the working tree alone. `BENCH_BROWSER_PATH` points at an installed browser when Playwright expects a different build.

- **Synthetic libraries**: seeded, so every run is the same. Titles, authors, series (about 40% of books), tags, descriptions of 300 to 850 characters, covers for 95%, reading states for 30%, highlights for 5%, device copies for 10% and a Goodreads import matching a quarter. `crates/core/examples/large_library.rs` writes them straight into a temporary library's database with a small real EPUB per book, so file checks read far less than they would from real books. `app/src/dev/syntheticLibrary.ts` makes the same shape for the browser mock: `?books=10000`, and `?onkobo=5000` to put some on the mock Kobo. Some series names are long enough to wrap, and every 150th book on the Kobo has a taller row.
- **Rust**: release profile (LTO, one codegen unit), warm file cache.
- **Interface**: the Vite production build with the mock left in (`VITE_MOCK=1`), driven by Playwright's headless WebKit at 1280x900. This is WebKit but not the WKWebView the app runs in, the mock answers from memory rather than over Tauri's IPC, and covers are small inline SVGs. Times run from an input event to the next frame, so about 16 ms is the floor. Before has the same mock flags added.

## What doesn't depend on the machine

| Measure | 1,000 | 10,000 | 25,000 |
| --- | ---: | ---: | ---: |
| `library_list` payload | 1.3 MB | 13 MB | 33 MB |
| Database queries to list the library, before | 2,001 | 20,001 | 50,001 |
| Database queries to list the library, after | 3 | 3 | 3 |
| Cards in the grid, before | 1,000 | 10,000 | 25,000 |
| Cards in the grid, after | 25 | 25 | 25 |
| DOM elements, grid, before | 5,655 | 55,318 | 138,138 |
| DOM elements, grid, after | 293 | 295 | 295 |
| DOM elements, list view, before | 11,562 | 111,738 | 278,704 |
| DOM elements, list view, after | 681 | 679 | 679 |
| Cards on the Kobo tab, before | 504 | 5,004 | 12,504 |
| Cards on the Kobo tab, after | 30 | 30 | 30 |

## Timings

Pending: the figures taken so far were measured while other builds were running, so none are recorded here.

### Library and commands

Pending a run on an idle machine.

### Interface

Pending a run on an idle machine.

## What changed

### Library and commands

- **Listing the library** ran two queries per book, and the highlight count had no index to use, so it read every highlight once per book. It now takes three queries in all (`crates/library/src/listing.rs`). It and the Goodreads matching also run off the main thread.
- **Finding a book you already have**, asked once or twice for each file imported from calibre or a Kobo, read and parsed the whole library each time, so importing grew with the square of its size. It now uses an index held in memory that temporary triggers keep current (`crates/library/src/similar.rs`). The first lookup builds it.

Opening the library, bulk edits, tidying, finding duplicates, matching Goodreads, the reading insights and the library check grow no faster than the library and were left alone.

### Interface

Before, every book was in the page. A library or device with more than 200 books is now windowed (`app/src/windowing.ts`, `app/src/useWindowing.ts`), and three smaller costs went with it: with no Kobo connected, every render refiltered and re-sorted the whole library; the default order was sorted again after every filter change, stripping leading articles on each comparison; and each keystroke rebuilt every book's search text.

### How windowing works

Only rows within a screen (at least 600 px) of the visible part are rendered, with blank space for the rest. Rows and headings are not all the same height, so each is measured when drawn and cached, and ones not yet seen are taken to be the most common height (`app/src/rowHeights.ts`). Until every row has been seen the scrollbar can be slightly off; a correction holds the row on screen where it is. Re-measuring is capped, so a fault can't loop. Series shelves out of view collapse into blank space. The focused book and a single selected one stay rendered wherever you scroll, selection works on the ordered ids rather than on what's rendered, and a windowed grid or list states its total in its group's label. A library or device of up to 200 books is rendered whole. In a larger one a search or filter stays windowed however few it leaves, so it doesn't draw up to 200 cards at once. Someone at the end of a list stays at the end while heights there are corrected.

Replies from `library_list` and `goodreads_matches`, which now run off the main thread, can overtake a later change's, so the interface asks again for any that were requested before one (`ReadCache.getCurrent`).

It is written here rather than taken from a library because it has to work inside the existing CSS grid, with its `auto-fill` columns, series headings and table rows, in one scrolling element. What it has to compute is small: a running total of row heights.

## Still open

- The library is sent to the interface as one JSON payload: 33 MB at 25,000 books, much of it descriptions. Leaving long fields out until a book is selected would cut it, but changes what every screen can assume about a book. Its transfer and parsing time in the app hasn't been measured.
- Nothing here needs a database index now. One on `annotations(book_id)` would save a single book's highlight count from reading all highlights, which takes well under a millisecond.
- Importing from a Kobo still reads that Kobo's copy records once per book.
- The Goodreads table, duplicate review and library check lists aren't windowed or timed.
- Blank rows during fast scrolling, which `content-visibility` once caused in WKWebView, haven't been checked for in the app.
