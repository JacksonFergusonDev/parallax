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
| `library_list` payload, before IPC slimming | 1.3 MB | 13.2 MB | 33.1 MB |
| `library_list` payload, after IPC slimming | 0.5 MB | 5.5 MB | 13.9 MB |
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

Measured on December 25, 2026 on an Apple M3 (8 cores, 16 GB) with macOS 27.2.1 and Rust 1.100.1, comparing `ce22211` (before) with the branch that added this page, before it was rebased onto the parser limits (after): `just bench-compare prepare`, then `just bench-compare run`. Each figure is the median of five samples, with the fastest and slowest in brackets. The 1-minute load average was between 2.5 and 4.3 across the run.

The interface timings come from Playwright's WebKit with a mock backend, not from the real app, so they leave out Tauri's IPC, including the transfer and parsing of the library payload.

At 10,000 books the grid first renders in 0.16 s instead of 4.7 s, `library_list` takes 84 ms instead of 449 ms, and 100 duplicate lookups take 12 ms instead of 6.1 s. The lookups are only the duplicate check, not a whole import.

Some things got slower at 1,000 books:

| Measure at 1,000 books | Before | After |
| --- | ---: | ---: |
| Scroll, median frame | 19 ms | 24 ms |
| Scroll, worst frame | 21 ms | 26 ms |
| Jump to the end | 22 ms | 34 ms |
| Search on On Kobo | 20 ms | 24 ms |
| Select all on On Kobo | 9 ms | 13 ms |

Editing 1,000 books one command at a time also took 2 or 3 ms longer in all at every size (79 to 82 ms in a library of 1,000).

These did not change in the December 25 pass:

- Opening the library (`Library::open`): 9.7 ms at 25,000 books, before and after.
- Finding duplicates across the library: 159 ms at 25,000 books.
- Checking every file: about 1.45 s at 25,000 books.

### Follow-up: IPC slimming and remaining lists (December 28, 2026)

Measured on December 28, 2026 with `just bench-library` (release profile, single pass before and after on the same machine) and `just bench-ui` (Playwright WebKit 2370). Omitting detail-only fields (`description`, `identifiers`, `contributors`, `language`, `publisher`, `published`, `words`) from `library_list` and loading them on demand via `library_book_detail` when you select a book cuts the payload by 58% and halves listing time:

| Measure | 1,000: before | 1,000: after | 10,000: before | 10,000: after | 25,000: before | 25,000: after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `library_list` (books, covers, reading, notes), ms | 7.4 | 4.3 | 85.7 | 43.6 | 219.1 | 110.3 |
| `library_list` rows as JSON values, ms | 1.9 | 1.1 | 17.3 | 9.4 | 43.3 | 24.1 |
| serialise the `library_list` payload, ms | 1.0 | 0.4 | 9.5 | 3.8 | 24.0 | 10.0 |
| `library_list` payload size, MB | 1.3 | 0.5 | 13.2 | 5.5 | 33.1 | 13.9 |

The browser mock timings (`just bench-ui`) stayed steady with the slim payload and roving keyboard navigation: at 25,000 books, first render of the grid took 234 ms (25 cards, 298 DOM elements), selecting a book took 20 ms, median scroll stayed at 24 ms (27 ms worst), and list view rendered 21 rows (683 DOM elements).

### Library and commands (ms unless stated)

| Measure | 1,000: before | 1,000: after | 10,000: before | 10,000: after | 25,000: before | 25,000: after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Library::open, ms | 0.5 (0.5–0.7) | 0.6 (0.5–0.7) | 4.1 (4.1–4.1) | 4.2 (4.1–4.4) | 9.7 (9.6–10) | 9.7 (9.6–11) |
| books(), ms | 4.2 (4.1–4.3) | 4.2 (4.2–4.2) | 56 (56–56) | 56 (56–58) | 137 (137–139) | 139 (137–144) |
| library_list (books, covers, reading, notes), ms | 19 (19–20) | 7.2 (7.1–7.2) | 449 (441–453) | 84 (84–89) | 2,107 (2,077–2,113) | 211 (210–213) |
| library_list rows as JSON values, ms | 1.9 (1.8–1.9) | 1.9 (1.9–2) | 19 (18–19) | 19 (19–19) | 47 (46–47) | 48 (47–48) |
| serialise the library_list payload, ms | 0.9 (0.9–0.9) | 0.9 (0.9–0.9) | 9.6 (9.3–9.6) | 9.5 (9.4–9.9) | 24 (23–24) | 24 (24–24) |
| library_list payload size, MB | 1.3 (1.3–1.3) | 1.3 (1.3–1.3) | 13 (13–13) | 13 (13–13) | 33 (33–33) | 33 (33–33) |
| goodreads_matches, ms | 5.6 (5.5–5.8) | 5.6 (5.5–5.7) | 69 (68–70) | 68 (68–70) | 174 (173–174) | 173 (173–193) |
| goodreads_insights, ms | 5.5 (5.3–5.5) | 5.6 (5.5–5.6) | 69 (68–70) | 69 (68–71) | 176 (175–176) | 176 (176–177) |
| books_on_any_device, ms | 0 (0–0) | 0 (0–0) | 0.1 (0.1–0.1) | 0.1 (0.1–0.1) | 0.2 (0.2–0.2) | 0.2 (0.2–0.2) |
| find duplicates, ms | 5 (5–5.1) | 5 (5–5.1) | 65 (64–66) | 65 (64–67) | 159 (158–159) | 159 (158–159) |
| check library (reads every file), ms | 57 (56–59) | 58 (56–59) | 577 (569–595) | 578 (577–590) | 1,453 (1,436–1,481) | 1,448 (1,427–1,471) |
| series gaps (comparison part of the check), ms | 0.1 (0.1–0.1) | 0.1 (0.1–0.1) | 0.5 (0.5–0.5) | 0.5 (0.5–0.6) | 1.4 (1.3–1.5) | 1.3 (1.2–1.6) |
| tidy genres plan, ms | 4.6 (4.5–4.6) | 4.5 (4.5–4.6) | 59 (59–60) | 59 (58–61) | 144 (143–147) | 144 (143–154) |
| 100 duplicate lookups (one per imported file), ms | 450 (449–455) | 1.3 (1.2–1.3) | 6,057 (6,036–6,137) | 12 (11–12) | 14,912 (14,898–15,029) | 30 (30–30) |
| retag 1,000 books (tidy genres), ms | 59 (56–61) | 62 (60–63) | 46 (45–47) | 44 (43–45) | 46 (46–48) | 44 (43–46) |
| edit 1,000 books (one command each), ms | 79 (78–79) | 82 (81–84) | 78 (77–79) | 80 (79–81) | 78 (77–79) | 80 (79–81) |

### Interface (ms unless stated)

| Measure | 1,000: before | 1,000: after | 10,000: before | 10,000: after | 25,000: before | 25,000: after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| first render of the grid | 498 (493–500) | 141 (138–144) | 4,699 (4,665–4,712) | 158 (156–159) | 20,079 (19,991–20,260) | 231 (230–233) |
| DOM elements, grid | 5,655 | 293 | 55,318 | 295 | 138,138 | 295 |
| cards or rows rendered, grid | 1,000 | 25 | 10,000 | 25 | 25,000 | 25 |
| type in search: first letter | 71 (69–71) | 17 (14–27) | 644 (636–648) | 29 (20–33) | 1,790 (1,773–1,814) | 49 (48–51) |
| type in search: third letter | 19 (19–20) | 20 (20–20) | 162 (156–165) | 21 (20–21) | 415 (410–429) | 22 (21–22) |
| clear the search | 125 (125–130) | 19 (18–19) | 1,363 (1,360–1,372) | 13 (12–19) | 3,684 (3,653–3,687) | 20 (19–20) |
| filter by genre | 22 (21–22) | 19 (19–20) | 199 (196–201) | 24 (23–25) | 525 (521–581) | 39 (38–39) |
| clear the genre filter | 124 (123–125) | 19 (18–19) | 1,369 (1,361–1,383) | 19 (19–19) | 3,651 (3,631–3,936) | 20 (20–21) |
| sort by author | 136 (134–138) | 19 (19–20) | 1,646 (1,637–1,660) | 31 (30–31) | 4,672 (4,664–4,856) | 52 (51–53) |
| reverse the sort | 133 (131–136) | 19 (18–20) | 1,886 (1,864–1,909) | 29 (29–29) | 6,866 (6,794–6,955) | 50 (49–51) |
| back to the default order | 129 (128–132) | 18 (18–19) | 1,496 (1,484–1,506) | 11 (10–13) | 4,074 (4,050–4,094) | 12 (9–13) |
| select a book | 83 (72–87) | 24 (19–26) | 710 (693–714) | 25 (20–26) | 1,946 (1,941–1,970) | 20 (18–28) |
| shift-click to extend the selection | 66 (66–76) | 15 (8–16) | 1,207 (1,202–1,221) | 16 (16–16) | 4,531 (4,513–4,556) | 15 (10–16) |
| clear the selection | 17 (10–17) | 17 (16–17) | 49 (32–60) | 17 (16–17) | 79 (74–83) | 16 (16–17) |
| select all | 16 (16–17) | 16 (15–17) | 53 (30–57) | 17 (16–17) | 86 (82–88) | 16 (16–17) |
| clear after select all | 16 (16–17) | 16 (15–17) | 43 (30–58) | 17 (16–18) | 75 (73–76) | 17 (16–17) |
| switch to Reading | 35 (33–36) | 18 (17–18) | 265 (260–269) | 20 (19–21) | 849 (843–857) | 24 (23–25) |
| switch back to Library | 133 (132–134) | 19 (18–19) | 1,443 (1,436–1,468) | 18 (17–19) | 3,875 (3,862–3,880) | 19 (18–19) |
| scroll 600 px: median frame | 19 (19–19) | 24 (24–25) | 75 (74–76) | 24 (23–24) | 190 (189–192) | 24 (24–24) |
| scroll 600 px: worst frame | 21 (21–21) | 26 (25–26) | 90 (89–92) | 26 (25–26) | 231 (229–272) | 28 (28–29) |
| jump to the end | 22 (21–23) | 34 (33–35) | 116 (114–119) | 33 (32–34) | 299 (295–311) | 31 (31–33) |
| group by series | 154 (152–154) | 24 (23–26) | 1,535 (1,526–1,536) | 27 (26–28) | 3,998 (3,991–4,026) | 31 (30–31) |
| ungroup | 141 (138–142) | 22 (21–22) | 1,508 (1,505–1,522) | 23 (23–23) | 4,010 (3,986–4,030) | 23 (23–24) |
| switch to list view | 192 (190–196) | 32 (31–32) | 1,995 (1,967–3,349) | 33 (33–34) | 5,365 (5,314–5,402) | 36 (35–37) |
| DOM elements, list | 11,562 | 681 | 111,738 | 679 | 278,704 | 679 |
| cards or rows rendered, list | 1,000 | 21 | 10,000 | 21 | 25,000 | 21 |
| select a row | 71 (69–72) | 13 (8–14) | 1,297 (727–1,326) | 9 (6–23) | 3,301 (3,263–3,373) | 18 (13–18) |
| search in list view | 27 (25–28) | 19 (18–20) | 209 (205–214) | 18 (15–20) | 543 (527–559) | 19 (18–19) |
| switch to On Kobo | 86 (83–87) | 45 (40–50) | 796 (791–836) | 49 (38–53) | 2,150 (2,145–2,171) | 56 (55–57) |
| cards rendered on On Kobo | 504 | 30 | 5,004 | 30 | 12,504 | 30 |
| select a book on On Kobo | 37 (36–38) | 9 (6–17) | 389 (382–389) | 14 (6–15) | 790 (784–808) | 11 (10–13) |
| select all on On Kobo | 9 (7–9) | 13 (12–14) | 40 (39–43) | 16 (13–17) | 53 (52–56) | 14 (14–15) |
| search on On Kobo | 20 (19–21) | 24 (23–24) | 109 (109–111) | 34 (33–36) | 277 (269–290) | 45 (43–45) |

## What changed

### Library and commands

- **Listing the library** ran two queries per book, and the highlight count had no index to use, so it read every highlight once per book. It now takes three queries in all (`crates/library/src/listing.rs`) and selects only the summary columns needed for grid cards, list rows, filtering, sorting and search, leaving descriptions, identifiers, contributors, publisher, language, publication date and word count out of `library_list` until `library_book_detail` loads them on demand when you select a book. Both `library_list` and Goodreads matching run off the main thread.
- **Database index and Kobo import**: schema migration 23 adds an index on `annotations(book_id)` so single-book highlight queries no longer scan every annotation, and `import_from_device` (`crates/core/src/kobo/import.rs`) loads existing Kobo copy records once before iterating instead of once per book.
- **Finding a book you already have**, asked once or twice for each file imported from calibre or a Kobo, read and parsed the whole library each time, so importing grew with the square of its size. It now uses an index held in memory that temporary triggers keep current (`crates/library/src/similar.rs`). The first lookup builds it.

Opening the library, bulk edits, tidying, finding duplicates, matching Goodreads, the reading insights and the library check grow no faster than the library and were left alone.

### Interface

Before, every book was in the page. Libraries and devices with more than 200 books, as well as the Goodreads books table (when expanded), duplicate review groups, and Check library lists (`GoodreadsTable`, `DuplicateReview`, `LibraryCheck` and `AuthorFixes`), are now windowed (`app/src/windowing.ts`, `app/src/useWindowing.ts`). Three smaller costs went with the first pass: with no Kobo connected, every render refiltered and re-sorted the whole library; the default order was sorted again after every filter change, stripping leading articles on each comparison; and each keystroke rebuilt every book's search text.

### How windowing works

Only rows within a screen (at least 600 px) of the visible part are rendered, with blank space for the rest. Rows and headings are not all the same height, so each is measured when drawn and cached, and ones not yet seen are taken to be the most common height (`app/src/rowHeights.ts`). Until every row has been seen the scrollbar can be slightly off; a correction holds the row on screen where it is. Re-measuring is capped, so a fault can't loop. Series shelves out of view collapse into blank space. The focused book and a single selected one stay rendered wherever you scroll, selection works on the ordered ids rather than on what's rendered, and a windowed grid or list states its total in its group's label. A library or device of up to 200 books is rendered whole. In a larger one a search or filter stays windowed however few it leaves, so it doesn't draw up to 200 cards at once. Someone at the end of a list stays at the end while heights there are corrected.

Replies from `library_list` and `goodreads_matches`, which now run off the main thread, can overtake a later change's, so the interface asks again for any that were requested before one (`ReadCache.getCurrent`).

It is written here rather than taken from a library because it has to work inside the existing CSS grid, with its `auto-fill` columns, series headings and table rows, in one scrolling element. What it has to compute is small: a running total of row heights.

## Still open

- Blank rows during fast scrolling, which `content-visibility` once caused in WKWebView, haven't been checked for in the app.
- IPC transfer and JSON parse time for the slimmed `library_list` payload (13.9 MB at 25,000 books) in WKWebView itself hasn't been timed separately from the browser mock.
