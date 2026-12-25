# Searching inside books

Decided December 25, 2026. The shared code is `crates/search` (`parallax-search`); the app's indexer and commands are `app/src-tauri/src/search.rs`, the dialog is `app/src/components/SearchInside.tsx`, and the CLI command is `parallax-cli library search`.

## Decision

The index is SQLite FTS5 in `search.sqlite` in the library folder, apart from the library database. It can always be rebuilt from the books, so it isn't migrated, exported, snapshotted or reverted. A missing or damaged file, or an older version's, is replaced without asking. A newer version's file is left alone and reported, so running an older Parallax doesn't throw away an index the newer one would have to rebuild.

It stores words and positions, never the text. The FTS5 table is contentless (`content=''`, `contentless_delete=1`), and a result's snippet is cut from the book when it's shown. Keeping the text too, compressed by section, made the index about twice the size (227 MB against 116 MB in the measurement below). The cost is that showing results opens the books they come from, and a book that can't be read at that moment shows its title and match count without passages.

## What is indexed

The text comes from the stored EPUB original, one passage per block element (split above 1,500 characters), with the chapter title from the book's contents. This is what the reader shows: repairs change only attribute values, and metadata edits live in the library database. Comics aren't searched, and DRM-protected or image-only books have no text. A book that can't be read is recorded as failed and tried again only when its file changes. A file that is missing or doesn't match its library row is recorded as unavailable and tried again later. A book that stopped the program while being read is left out after three attempts. `parallax_epub::text` caps the unpacked size, spine entries and passages it reads from one book, so a book past a cap is indexed in part.

Change `VERSION` in `crates/search/src/index.rs` whenever `parallax_epub::text` splits books differently, because a passage is found again by its block number.

## Words and queries

Both sides fold text the same way in Rust (NFKD without combining marks, lower case) and hand FTS5 plain words, so accents and case never matter and nothing typed can reach FTS5's query syntax. Words are all required, quotes make a phrase, and the last word typed also matches as a prefix once it has three letters (one is enough in the scripts indexed by character). Above 20,000 matching passages the results aren't ranked by relevance, and a new search cancels the one before it. When three or more unquoted words are found nowhere together, passages with some of them are shown and labelled as such. Books containing the words together come first, then by BM25.

Chinese, Japanese, Korean, Thai, Lao, Khmer and Myanmar text is indexed a character at a time, so a run of characters matches as a phrase. This finds any substring, without knowing where words begin, and ranks less well than a dictionary segmenter would.

## Size and opt-in

The index takes about **400 KB for each novel** (393 KB measured at 1,000 books), so a library of 1,000 books needs about 400 MB, often more than the books' own files. That's too much to spend without asking, so searching inside books is off until you turn it on, in the search dialog or in Settings › Library. Turning it off deletes the file. Indexing stops while free disk space is below 1 GB plus what's still needed.

Search would be worth turning on by default at about 100 KB a book or less with nothing lost. No option in the comparison below gets there. If the format changes, update `BYTES_PER_BOOK` (the estimate shown before turning it on), the size in this section and the changelog. `ON_BY_DEFAULT` in `crates/search/src/lib.rs` is the one place that sets the default.

## Background work and sharing

The app reads one book at a time on its own thread, a few seconds after launch and then whenever a look every 20 seconds finds the library changed. It rests between books, can be paused for the session, and resumes where it stopped because each book is its own transaction. On Windows it holds the library lock while reading a file, so a book can be removed or replaced safely.

The app and the CLI may run together. SQLite serialises their writes, `search.lock` is held shared while the index is in use and exclusively to replace it, and `search.indexing.lock` lets only one process read books at a time. While off, the CLI's `--once` reads into a temporary index.

## Opening a result

A result passes the document's `href`, the exact snippet text and a rough fraction to the reader, which finds the snippet as whole words in that document, takes the occurrence nearest the fraction, and falls back to the fraction. The saved reading place is kept until the reader is moved.

## Measurements

300 synthetic text-only books (230 MB of text, 96 MB of EPUB files), on an Apple silicon Mac, with the parsing, SQLite and decompression crates optimised:

| Measure | Result |
| --- | --- |
| Index size | 116 MB |
| Building it from nothing | 30 s |
| Query for a remembered line | under 40 ms |
| Query for very common words (about 300,000 matching passages) | 0.4 to 0.9 s |

Text-only books are the worst case for size relative to the files: covers, fonts and pictures make real EPUBs larger without adding to the index.

## Format comparison

Measured December 25, 2026, to choose whether to change the format. **Nothing here has been adopted yet.** The corpus is 1,000 books of about 504 KB of text each (87,000 words), made from the Rust documentation's prose and Japanese and Chinese message catalogues with a second-order Markov chain, one book in twenty in Chinese or Japanese. A second set of 14 books of unrepeated real paragraphs checks the ratios. Sizes don't depend on machine load. Times taken so far do, so accurate build, query, add and remove times are still to be measured.

| Index | KB a book | Real prose | What changes |
| --- | --- | --- | --- |
| As built: FTS5, one row a paragraph, ids by section | 395 | 362 | |
| Consecutive row ids | 328 | 324 | Nothing is lost |
| Consecutive row ids, then `optimize` | 337 | | No gain |
| 16 KB or 64 KB pages | 327 to 338 | | No real gain |
| `detail=column` | 316 | | Phrases need the text |
| `columnsize=0` | 277 | | Loses `contentless_delete`, so removing a book needs its words |
| Rows of about 4 KB of text | 243 | 233 | The matching paragraph is found by reading the section, and unquoted words can need hundreds of sections read |
| Rows of 4 KB, `detail=column` | 155 | 119 | Phrases are checked against the text, rare ones at the cost of hundreds of sections; no relevance ranking |
| `detail=none`, one row a paragraph | 158 | 147 | Phrases and Chinese or Japanese are checked against the EPUB; no relevance ranking |
| The same, with a zstd text store and dictionary | 455 | | Larger than the index it replaces |
| `detail=none`, one row a chapter | 48 | 47 | A common word takes over 10 s |
| tantivy 0.26, positions, merged | 205 | 217 | Another engine |
| tantivy 0.26, no positions, merged | 111 | | Phrases need the text |

Compressing the finished file in 4 to 64 KB blocks with zstd (levels 1 to 19, with and without a trained dictionary) leaves 50 to 61% of the index as built, 55 to 60% with consecutive ids, and 68 to 72% with 4 KB rows. The best combination is about 170 KB a book. That needs a compressing SQLite VFS, which would put third-party code between SQLite and the file, and so between two processes and a crash. From what is known of the candidates, not checked again for this comparison: ZipVFS is proprietary, sqlite-zstd compresses rows of ordinary tables and can't reach FTS5's, and the others are little maintained. None is worth it for that gain.

tantivy would add about 3.9 MB to a stripped binary and 37 crates that aren't in `Cargo.lock` (all under licences compatible with GPL-3.0). It peaked at 200 to 330 MB of memory while building against 15 MB for FTS5, and allows one writer at a time across processes. Accent folding, prefixes and unspaced scripts work either way, since `words.rs` prepares the text.

A custom format isn't worth building. A positional index holds the order of the words, and the order-0 entropy of that is 108 KB a book for this corpus, so even an ideal one would not reach 100 KB.

For a first page of results at 1,000 books (20 books of up to 3 passages), the index as built reads 20 to 60 sections of 60 paragraphs. With 4 KB rows and `detail=column`, the median is 669 sections (5.7 MB unpacked) for a quoted phrase, 1,827 for a phrase whose last word is unfinished and 166 for Chinese or Japanese, against 26, 22 and 57. Common phrases stay near 30, since a page fills quickly. With 4 KB rows and every position kept, an unquoted line of six words takes 390 sections against 20, because its words can be in different paragraphs of a row. Every option finds the same matches as the current index on the test queries at 200 books.

For 10,000 books, multiply the sizes: 3.9 GB as built, 3.3 GB with consecutive ids, 2.4 GB with 4 KB rows and 2.1 GB with tantivy.

## Known limits

- A phrase split across two paragraphs doesn't match.
- A snippet that appears twice close together in one document may open at the other appearance.
- Very common words are slow in a large library, and their results aren't ranked by relevance.
