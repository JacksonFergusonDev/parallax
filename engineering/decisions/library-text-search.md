# Searching inside books

Decided December 25, 2026. The shared code is `crates/search` (`parallax-search`); the app's indexer and commands are `app/src-tauri/src/search.rs`, the dialog is `app/src/components/SearchInside.tsx`, and the CLI command is `parallax-cli library search`.

## Decision

The index is SQLite FTS5 in `search.sqlite` in the library folder, apart from the library database. It can always be rebuilt from the books, so it isn't migrated, exported, snapshotted or reverted. A missing, damaged or differently versioned file is replaced without asking.

It stores words and positions, never the text. The FTS5 table is contentless (`content=''`, `contentless_delete=1`), and a result's snippet is cut from the book when it's shown. Keeping the text too, compressed by section, made the index about twice the size (227 MB against 116 MB in the measurement below). The cost is that showing results opens the books they come from, and a book that can't be read at that moment shows its title and match count without passages.

## What is indexed

The text comes from the stored EPUB original, one passage per block element (split above 1,500 characters), with the chapter title from the book's contents. This is what the reader shows: repairs change only attribute values, and metadata edits live in the library database. Comics aren't searched, and DRM-protected or image-only books have no text. A book that can't be read is recorded as failed and tried again only when its file changes.

Change `VERSION` in `crates/search/src/index.rs` whenever `parallax_epub::text` splits books differently, because a passage is found again by its block number.

## Words and queries

Both sides fold text the same way in Rust (NFKD without combining marks, lower case) and hand FTS5 plain words, so accents and case never matter and nothing typed can reach FTS5's query syntax. Words are all required, quotes make a phrase, and the last word typed also matches as a prefix. When three or more unquoted words are found nowhere together, passages with some of them are shown and labelled as such. Books containing the words together come first, then by BM25.

Chinese, Japanese, Korean, Thai, Lao, Khmer and Myanmar text is indexed a character at a time, so a run of characters matches as a phrase. This finds any substring, without knowing where words begin, and ranks less well than a dictionary segmenter would.

## Background work and sharing

The app reads one book at a time on its own thread, a few seconds after launch and then whenever a look every 20 seconds finds the library changed. It rests between books, can be paused for the session, and resumes where it stopped because each book is its own transaction. On Windows it holds the library lock while reading a file, so a book can be removed or replaced safely.

The app and the CLI may run together. SQLite serialises their writes, and `search.lock` is held shared while the index is in use and exclusively to replace it.

## Opening a result

A result passes the document's `href`, the exact snippet text and a rough fraction to the reader, which finds the snippet in that document and falls back to the fraction. The saved reading place is kept until the reader is moved.

## Measurements

300 synthetic text-only books (230 MB of text, 96 MB of EPUB files), on an Apple silicon Mac, with the parsing, SQLite and decompression crates optimised:

| Measure | Result |
| --- | --- |
| Index size | 116 MB |
| Building it from nothing | 30 s |
| Query for a remembered line | under 40 ms |
| Query for very common words (about 300,000 matching passages) | 0.4 to 0.9 s |

Text-only books are the worst case for size relative to the files: covers, fonts and pictures make real EPUBs larger without adding to the index. `detail=column` or `detail=none` would shrink it further but drop phrase queries.

## Known limits

- A phrase split across two paragraphs doesn't match.
- A snippet that appears twice in one document opens at its first appearance.
- Very common words are slow in a large library, since every match is ranked.
