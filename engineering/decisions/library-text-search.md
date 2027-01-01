# Searching inside books

Decided December 25, 2026. The shared code is `crates/search` (`parallax-search`); the app's indexer and commands are `app/src-tauri/src/search.rs`, the dialog is `app/src/components/SearchInside.tsx`, and the CLI command is `parallax-cli library search`.

## Decision

The index is SQLite FTS5 in `search.sqlite` in the library folder, apart from the library database. It can always be rebuilt from the books, so it isn't migrated, exported, snapshotted or reverted. A missing or damaged file, or an older version's, is replaced without asking. A newer version's file is left alone and reported, so running an older Parallax doesn't throw away an index the newer one would have to rebuild.

It stores words and positions, never the text. The FTS5 table is contentless (`content=''`, `contentless_delete=1`), and a result's snippet is cut from the book when it's shown. Keeping the text too, compressed by section, made the index about twice the size (227 MB against 116 MB in an early measurement of 300 books). The cost is that showing results opens the books they come from, and a book that can't be read at that moment shows its title and match count without passages.

Each paragraph is one row. Rows are numbered one after another, a book's in one run, and a section's id is the row id of its first paragraph, so a row leads to its section and block without a third table. Numbers are never used again: a counter is read and moved in the transaction that stores the book.

## What is indexed

The text comes from the stored EPUB original, one passage per block element (split above 1,500 characters), with the chapter title from the book's contents. This is what the reader shows: repairs change only attribute values, and metadata edits live in the library database. Comics aren't searched, and DRM-protected or image-only books have no text. A book that can't be read is recorded as failed and tried again only when its file changes. A file that is missing or doesn't match its library row is recorded as unavailable and tried again later. A book that stopped the program while being read is left out after three attempts. `parallax_epub::text` caps the unpacked size, spine entries and passages it reads from one book, so a book past a cap is indexed in part.

Change `VERSION` in `crates/search/src/index.rs` whenever `parallax_epub::text` splits books differently, because a passage is found again by its block number.

## Words and queries

Both sides fold text the same way in Rust (NFKD without combining marks, lower case) and hand FTS5 plain words, so accents and case never matter and nothing typed can reach FTS5's query syntax. Words are all required, quotes make a phrase, and the last word typed also matches as a prefix once it has three letters (one is enough in the scripts indexed by character). Above 20,000 matching passages the results aren't ranked by relevance, and a new search cancels the one before it. When three or more unquoted words are found nowhere together, passages with some of them are shown and labelled as such. Books containing the words together come first, then by BM25.

Chinese, Japanese, Korean, Thai, Lao, Khmer and Myanmar text is indexed a character at a time, so a run of characters matches as a phrase. This finds any substring, without knowing where words begin, and ranks less well than a dictionary segmenter would.

## Size and opt-in

The index takes about **330 KB for each novel** (328 KB on the comparison's corpus and 324 KB on real prose, below), so a library of 1,000 books needs about 330 MB, which can be more than the books' own files. That's too much to spend without asking, so searching inside books is off until you turn it on, in the search dialog or in Settings › Library. Turning it off deletes the file. Indexing stops while free disk space is below 1 GB plus what's still needed.

Search would be worth turning on by default at about 100 KB a book or less with nothing lost. No option in the comparison below gets there. If the format changes, update `BYTES_PER_BOOK` (the estimate shown before turning it on, and used by the free space check), the size in this section and the changelog. `ON_BY_DEFAULT` in `crates/search/src/lib.rs` is the one place that sets the default.

## Background work and sharing

The app reads one book at a time on its own thread, a few seconds after launch and then whenever a look every 20 seconds finds the library changed. It rests between books, can be paused for the session, and resumes where it stopped because each book is its own transaction. On Windows, which can't move a file that's open, it holds the library's files in place while reading one, so removing a book or going back to a snapshot waits for it.

The app and the CLI may run together. SQLite serialises their writes, `search.lock` is held shared while the index is in use and exclusively to replace it, and `search.indexing.lock` lets only one process read books at a time. While off, the CLI's `--once` reads into a temporary index.

## Opening a result

A result passes the document's `href`, the exact snippet text and a rough fraction to the reader, which finds the snippet as whole words in that document, takes the occurrence nearest the fraction, and falls back to the fraction. The saved reading place is kept until the reader is moved.

## Format comparison

Measured December 25, 2026, to choose the format. **Consecutive row ids on FTS5 was adopted.** The format before it numbered a row by its section's id and block number (`section * 65536 + block`), which cost 20% more space for no gain.

### How it was measured

- **Machine:** Apple M3, 8 cores, release build, with a 1-minute load of 2.0 to 2.8 throughout the timing run.
- **Corpus:** 1,000 books of about 504 KB of text each (87,000 words), made from the Rust documentation's prose and Japanese and Chinese message catalogues with a second-order Markov chain, one book in twenty in Chinese or Japanese. A second set of 14 books of unrepeated real paragraphs checks the sizes.
- **Queries:** 20 each of a remembered line (six words from a paragraph, unquoted), a quoted phrase of three words, the start of a word, and Chinese or Japanese; 10 of the commonest words and 10 of the commonest pairs; and 20 each of a phrase whose last word is unfinished and a phrase that runs across two paragraphs.
- **What a query did:** found the candidates, ranked them where the index can, and read the books' sections to fill a first page of 20 books with up to 3 passages each.
- **Samples:** three rounds in different orders. Warm times have 300 samples for each kind (150 for common words and pairs, and 90 to 285 for some kinds of the slowest option, which ran out of its time budget), cold times a fifth as many, building 3, and adding or removing a book 30.

The harness isn't in the repository. Its limits:

- It isn't the app's code. It leaves out the fallback to passages with some of the words, and the ordering of books that have the words together first.
- It checked that every option finds the same paragraphs as the format before, on these queries at 200 books. It didn't compare how they rank them.
- The corpus is generated, so its vocabulary is narrower than a real library's, and its books are minimal EPUBs with sections of 60 paragraphs.
- "Cold" means a new connection. The operating system's file cache was warm.
- Only 1,000 books were timed.

### Size and building

| Index | KB a book | Real prose | ms to build a book | Peak memory | What changes |
| --- | --- | --- | --- | --- | --- |
| FTS5, ids by section (before) | 395 | 362 | 31.0 | 15 MB | |
| **FTS5, consecutive ids** | **328** | **324** | **28.6** | **15 MB** | Nothing is lost |
| Rows of about 4 KB of text | 243 | 233 | 24.2 | 15 MB | A result's paragraph is found by reading the section |
| Rows of 4 KB, `detail=column` | 155 | 119 | 21.5 | 15 MB | Phrases are checked against the text; no relevance ranking |
| `detail=none`, one row a paragraph | 158 | 147 | 23.3 | 14 MB | Phrases and Chinese or Japanese are checked against the text; no relevance ranking |
| tantivy 0.26, positions, merged | 205 | 217 | 85.0 | 323 MB | Another engine |

### Query and update times

Warm queries, median and 95th percentile in milliseconds. Adding and removing are medians.

| Query | Before | Consecutive ids | 4 KB rows | 4 KB `column` | `none` | tantivy |
| --- | --- | --- | --- | --- | --- | --- |
| Remembered line | 76 / 136 | 70 / 112 | 98 / 480 | 83 / 484 | 10 / 18 | 2.6 / 3.8 |
| Quoted phrase | 19 / 68 | 16 / 74 | 16 / 58 | 141 / 1001 | 14 / 134 | 4.1 / 17 |
| Common pair | 95 / 193 | 91 / 193 | 187 / 206 | 179 / 182 | 97 / 169 | 71 / 131 |
| Unfinished phrase | 52 / 355 | 46 / 330 | 30 / 151 | 332 / 3462 | 55 / 384 | 35 / 52 |
| Phrase across paragraphs | 18 / 53 | 16 / 49 | 11 / 103 | 94 / 3534 | 13 / 52 | 0.6 / 3.7 |
| Common word | 124 / 214 | 124 / 214 | 177 / 180 | 177 / 180 | 121 / 210 | 67 / 112 |
| Start of a word | 15 / 68 | 14 / 87 | 79 / 195 | 78 / 187 | 16 / 74 | 8.4 / 25 |
| Chinese or Japanese | 6.7 / 15 | 6.8 / 15 | 8.1 / 14 | 25 / 224 | 8.6 / 53 | 4.8 / 8.3 |
| Adding a book | 19 | 18 | 17 | 15 | 17 | 72 |
| Removing a book | 8.9 | 8.9 | 2.6 | 2.6 | 9.3 | 24 |

### What was decided

- **Consecutive ids** are smaller than what they replace and about as fast, with nothing lost.
- **4 KB rows** save another quarter, but an unquoted line, a common word and the start of a word got much slower, because a row holds many paragraphs and each candidate has to be read.
- **4 KB rows with `detail=column`** took over a second for some phrases, and without positions FTS5 can't rank.
- **`detail=none`** is quick for most queries, but can't rank, and its slow cases for phrases and Chinese or Japanese were slower.
- **tantivy** is the option to revisit if search speed or size becomes a problem. It was the fastest for every kind of query (except the median of an unfinished phrase, where 4 KB rows were quicker) and is 38% smaller than consecutive ids. It costs three times as long to build and four times as long to add a book, about 320 MB of memory while building against 15 MB, 37 new crates and 3.85 MB of binary, and allows one writer at a time across processes. Its phrase-prefix query stops at 50 expansions unless told otherwise, which silently missed matches.

Also measured for size only: `optimize`, 16 KB and 64 KB pages gained nothing; `columnsize=0` loses `contentless_delete`; a zstd text store with `detail=none` came to 455 KB; one row a chapter came to 48 KB but took over 10 s for a common word; and tantivy without positions came to 111 KB without phrases. Compressing the finished file with zstd in 4 to 64 KB blocks left 55 to 60% of the index with consecutive ids, but needs a compressing SQLite VFS between SQLite and the file, and so between two processes and a crash. None of the candidates, from what is known of them (not checked again), is maintained and licensed well enough to be worth it. A custom format isn't worth building either: the order-0 entropy of the words' order alone is 108 KB a book on this corpus.

For 10,000 books, multiply the sizes: about 3.3 GB with consecutive ids and 2.1 GB with tantivy.

## The app's search, timed

The search as built before the row ids changed, through the release CLI on the same 1,000 books, so each time includes starting a process and listing the library. Building took 39 s and the index was 393 KB a book. With consecutive ids the app's index on those books is 326 KB a book. The times haven't been measured again since the change.

| Query | Median ms | 95th percentile ms | Samples |
| --- | --- | --- | --- |
| Remembered line | 104 | 146 | 100 |
| Quoted phrase | 29 | 82 | 100 |
| Common pair | 106 | 224 | 50 |
| Common word | 162 | 270 | 50 |
| Start of a word | 26 | 81 | 100 |
| Chinese or Japanese | 17 | 27 | 100 |
| Catching up after adding a book | 11 | 34 | 20 |
| Catching up after removing one | 19 | 22 | 20 |

## Known limits

- A phrase split across two paragraphs doesn't match.
- A snippet that appears twice close together in one document may open at the other appearance.
- Very common words are slow in a large library, and their results aren't ranked by relevance.
