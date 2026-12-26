# Vendored boko

A copy of [boko](https://github.com/zacharydenton/boko) 0.6.0 (GPL-3.0-or-later) with four fixes and a set of checks for damaged files, used through `[patch.crates-io]` in the root `Cargo.toml`. Delete this folder and that patch entry once a release contains all of them. Verified 2026-11-06: upstream's fix for the link bug plus the combo fix give the same results as this copy on six real books.

- AZW3 links: `kindle:pos` links were rewritten to `#aid-X` while the `aid` attributes they point at were stripped, so internal links lost their targets. `transform::aid_to_id` turns them into ids first. Upstream has a better fix in open [PR #37](https://github.com/zacharydenton/boko/pull/37), so this one isn't being submitted.
- Combo files: each half can hold resources, and `kindle:embed` numbers them as one list, but only the KF8 half was searched, so images in the first half and the cover were lost. `import/azw3.rs` now keeps a range for each half, as calibre and KindleUnpack do. Submitted upstream in open [PR #39](https://github.com/zacharydenton/boko/pull/39).
- AZW3 ASIN: every AZW3 got the placeholder ASIN `EBOK000000` in EXTH 113, and a Kindle names a sideloaded book's cover thumbnail after its ASIN, so all books shared one thumbnail. `export/azw3/kf8.rs` now uses the book's UUID identifier, as calibre does, or a stable value derived from its identifier and title. Submitted upstream in open [PR #40](https://github.com/zacharydenton/boko/pull/40).
- MOBI contents: a MOBI with no NCX index got a one-entry TOC. `import/mobi.rs` now reads the contents page named in `<guide>`, as calibre does. Not reported upstream as of 2026-11-06.

Damaged and hostile files. Each change has a test in `crates/convert/tests/hostile.rs` that fails without it, and valid books read as before. The first two were found by fuzzing (see [fuzzing](../../engineering/fuzzing.md)), as was the repeated spine; the rest came from reading the code. None of these is reported upstream as of 2026-12-25.

- `mobi/transform.rs`: a skeleton index pointing outside the text, or out of order, panicked while resolving a `kindle:pos` link. The bounds are now clamped to the text.
- `import/epub.rs`: a spine listing one document thousands of times made an enormous book. A document listed again is still repeated, up to 1,000 times or 16 MB in all.
- `import/epub.rs`, `util.rs`: a `container.xml` or other XML describing the book could expand to 512 MB and then grow as it was decoded. These are now capped at 64 MB; chapters and resources keep the 512 MB cap.
- `mobi/parser.rs`, `import/azw3.rs`, `import/mobi.rs`: PDB record offsets that go back and forth let one megabyte be read as gigabytes. A file whose records add up to more than four times its size is now refused. A few offsets that are merely wrong are not.
- `mobi/parser.rs`: a table of contents whose entries each name the one before as their parent overflowed the stack. Entries nest at most 32 deep; deeper ones are listed beside their parent.
- `mobi/huffcdic.rs`: phrase dictionary entries can all point at one long phrase, or each expand to hundreds of copies of another, costing gigabytes. The dictionary, with what has been expanded from it, is capped at 32 MB.
- `import/azw3.rs`, `import/mobi.rs`: the HUFF record count was looped over as given, up to four billion times. It is now at most the number of records.
- `mobi/index.rs`: an IDXT entry count was looped over as given, and offsets that go back and forth parsed one record over and over. The count is now at most what the record holds, and the entries parsed at most twice its size.
- `import/azw3.rs`: skeletons or divs claiming the whole text were copied thousands of times. The copies are now bounded at four times the text. Two sums of positions near `u32::MAX` also saturate; they stopped builds that check for overflow.

`optimize.rs` also gates `css_referenced_text` behind `optimize-images`, the only feature that calls it. Without this, building with `default-features = false` warns about dead code. This is a build cleanup, not a behaviour change.

Only `src/`, `LICENSE` and a trimmed `Cargo.toml` (no CLI binary, tests or examples) are kept.
