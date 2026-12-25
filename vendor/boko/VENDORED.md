# Vendored boko

A copy of [boko](https://github.com/zacharydenton/boko) 0.6.0 (GPL-3.0-or-later) with four fixes and a set of checks for damaged files, used through `[patch.crates-io]` in the root `Cargo.toml`. Delete this folder and that patch entry once a release contains all of them. Verified 2026-11-06: upstream's fix for the link bug plus the combo fix give the same results as this copy on six real books.

- AZW3 links: `kindle:pos` links were rewritten to `#aid-X` while the `aid` attributes they point at were stripped, so internal links lost their targets. `transform::aid_to_id` turns them into ids first. Upstream has a better fix in open [PR #37](https://github.com/zacharydenton/boko/pull/37), so this one isn't being submitted.
- Combo files: each half can hold resources, and `kindle:embed` numbers them as one list, but only the KF8 half was searched, so images in the first half and the cover were lost. `import/azw3.rs` now keeps a range for each half, as calibre and KindleUnpack do. Submitted upstream in open [PR #39](https://github.com/zacharydenton/boko/pull/39).
- AZW3 ASIN: every AZW3 got the placeholder ASIN `EBOK000000` in EXTH 113, and a Kindle names a sideloaded book's cover thumbnail after its ASIN, so all books shared one thumbnail. `export/azw3/kf8.rs` now uses the book's UUID identifier, as calibre does, or a stable value derived from its identifier and title. Submitted upstream in open [PR #40](https://github.com/zacharydenton/boko/pull/40).
- MOBI contents: a MOBI with no NCX index got a one-entry TOC. `import/mobi.rs` now reads the contents page named in `<guide>`, as calibre does. Not reported upstream as of 2026-11-06.

Damaged and hostile files, found by the tests in `crates/convert/tests/` (see [fuzzing](../../engineering/fuzzing.md)). Valid books read as before. None of these is reported upstream as of 2026-12-25.

- `mobi/transform.rs`: a skeleton index pointing outside the text, or out of order, panicked while resolving a `kindle:pos` link. The bounds are now clamped to the text.
- `mobi/parser.rs`: PDB record offsets that go back and forth let one megabyte be read as gigabytes. Such a record list is now refused.
- `mobi/parser.rs`: a table of contents whose entries each name the one before as their parent overflowed the stack. Entries nest at most 32 deep; deeper ones are listed beside their parent.
- `mobi/huffcdic.rs`: phrase dictionary entries can all point at one long phrase, or each expand to hundreds of copies of another, costing gigabytes. The dictionary, with what has been expanded from it, is capped at 32 MB.
- `import/epub.rs`: a spine listing one document thousands of times made an enormous book. Each document is read once.
- `import/azw3.rs`, `import/mobi.rs`: the HUFF record count was looped over as given, up to four billion times. It is now at most the number of records.
- `mobi/index.rs`: an IDXT entry count and its offsets were trusted, so one record could be parsed over and over; CNCX offsets could overflow.
- `import/azw3.rs`: skeletons or divs claiming the whole text could be copied thousands of times, and two position sums could overflow. The copies are now bounded and the sums saturate.

`optimize.rs` also gates `css_referenced_text` behind `optimize-images`, the only feature that calls it. Without this, building with `default-features = false` warns about dead code. This is a build cleanup, not a behaviour change.

Only `src/`, `LICENSE` and a trimmed `Cargo.toml` (no CLI binary, tests or examples) are kept.
