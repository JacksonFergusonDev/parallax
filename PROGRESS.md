# Progress

The maintainer handoff: where things stand, what's open and what's next. Update it when those change or at a release, not for routine fixes. [CHANGELOG.md](CHANGELOG.md) records user-visible changes and Git history records the rest.

[Engineering index](engineering/README.md) · [Hardware checks](engineering/hardware-checks.md) · [Hardware results](engineering/hardware-results.md) · [Releasing](engineering/releasing.md)

## State of the project

- Kindle support: sending as AZW3 with page numbers (calibre's accurate method) and thumbnails, comics as fixed-layout AZW3, updating, removal, adding books, progress from KRDS sidecars, highlights from My Clippings and KRDS sidecars, Send to Kindle email, over a drive or MTP through mtp-rs. Not yet run on a Kindle; see the [Kindle decision](engineering/decisions/kindle.md) and [Kindle hardware checks](engineering/kindle-hardware-checks.md). Browser mock flags: `?kindle`, `?kindle=drive`, `?kindle=busy`, `&kindle_email=…`.
- Kobo library management, native collections, reading stats, backups with revert, and device reports. The reference Libra 2 results cover the workflows tested on each date. Untested or read-only Kobos are explained in setup or with a main-window banner, and `TESTED_MODELS` in `crates/device-kobo/src/support.rs` lists models with hardware results.
- Desktop EPUB and comic readers, reading places kept in step between a Kobo and the desktop reader, comic preparation for Kobo and Kindle, comic metadata lookups, PDF comics imported as CBZ, and ZIP and 7z bundle import.
- First-run setup covers connecting a Kobo, importing its books, settings, appearance and a short tour. Browser mock flags: `?setup` (with `&kobo=later` or `&kobo=none`), `?untested`, `?readonly`.
- Releases: a tag-driven workflow builds the universal macOS app (`.dmg` and `.app.tar.gz`), Linux AppImage and `.deb` packages (x64 and arm64, with `/lib/udev/rules.d/69-parallax-kindle.rules` in the `.deb`), Windows NSIS installers (x64 and arm64), and 6-target CLI archives (`.tar.gz` and `.zip`), writes the 12-entry `latest.json` updater manifest, publishes a GitHub release from CHANGELOG.md, redeploys the site in `site/` and updates the Homebrew formula. The app checks for signed updates and can download them in the background.
- Verification: prek runs quick checks on commit and builds, lints, type checks and tests on push. CI checks all six native Rust and desktop targets (macOS arm64 and x64, Linux x64 and arm64, Windows x64 and arm64) and runs the desktop E2E suite (`scripts/reader-e2e.mjs`) on macOS WKWebView (two parallel Apple silicon jobs), Linux WebKitGTK, and Windows WebView2. The manual Portability workflow remains for ad-hoc Linux and Windows native runs. Renovate opens weekly dependency PRs for manual review.

## Current

- 0.1.3 is released. Unreleased: cross-platform Linux and Windows desktop app and CLI support (builds, WebView E2E, and release pipeline), Kindle support, Export Library, PDF comics, Kobo place sync, searching inside books, every highlight in one place, large-library speed, limits on damaged and hostile files, and keyboard and screen reader support. macOS releases are signed ad hoc until there's a Developer ID, and Windows installers are unsigned.

## Unresolved

- The hardware checklist tracks open Kobo verification. Only the Libra 2 on macOS has a physical-device record so far.
- Physical-device verification on Linux and Windows is open for both Kobo (mount discovery, eject, database writes) and Kindle (USB drive, Linux udev and `gvfs`/`kio` MTP handling, Windows WPD MTP).
- Every Kindle hardware check is open. A friend's Kindle is available for a first run. The riskiest parts are MTP on macOS (photo import service, other apps holding the device), thumbnails and APNX on the device, KRDS fields and positions on current firmware (highlight text assumes KF8 positions are byte offsets), and fixed-layout comics, which lack the RESC record KindleGen writes.
- The [architecture](engineering/architecture.md) work (PRs [#114](https://github.com/JacksonFergusonDev/parallax/pull/114) to [#124](https://github.com/JacksonFergusonDev/parallax/pull/124)) has only run against fixtures and the browser mock. Before the next release, run the hardware checks listed in [#116](https://github.com/JacksonFergusonDev/parallax/pull/116) (what happens when a Kobo connects, in the app and the CLI) and [#119](https://github.com/JacksonFergusonDev/parallax/pull/119) (ejecting, unplugging and editing during a send, on a Kobo and on a Kindle over drive and MTP).
- **Release blocker:** two disposable copies disappeared from a Libra 2 after eject, with both kepubify 4.0.4 and 5.0.0, and the outcome changed with the destination path. Isolate that variable before the next release. [Verification results and next checks](engineering/verification-2026-12-10.md)
- **Release blocker:** removing a book and sending it again restores the old chapter address without checking it against the new file, so after the kepubify 5 upgrade ([#59](https://github.com/JacksonFergusonDev/parallax/pull/59)) it can resume at different text. Fix it, then repeat K2–K5 on the Libra 2, which passed reading-place sync in both directions on #59 before the merge.
- KOReader reading history ([#60](https://github.com/JacksonFergusonDev/parallax/pull/60)) has only run against fixtures. Import it from a Kobo that has KOReader, and check that it's still shown after a restart.
- Check reader input, the real desktop cover-upscale review flow, and authenticated Metron lookups.
- Run the [VoiceOver checklist](engineering/accessibility.md#voiceover-checklist) in the built app, and check there that Tab, Escape and the arrows behave as they do in the tests, which use jsdom.
- Try these in the built app, as they've only run in tests and the browser mock: importing a PDF comic (it's now read in a child process), indexing a real library and opening search results, opening passages from Reading → Highlights, and trackpad scrolling in a library of more than 200 books with rows of different heights.
- Real DRM-free Kindle files were checked against calibre. Combo MOBI and real KFX checks remain open. Remove the [vendored boko patch](vendor/boko/VENDORED.md) after upstream releases all four local fixes (boko#37, #39, #40 and the MOBI contents fix) and its checks for damaged files, which haven't been reported upstream yet.

## Next

- Run the outstanding release hardware checks and collect reports from additional Kobo models.
- Bring the user-facing pages in `docs/` onto the site. Add app screenshots to the site's landing page.
- Run the Kindle hardware checks, then add tested models to `TESTED_MODELS` in `crates/device-kindle/src/models.rs`. Additional comic processing remains future work.
- Possible follow-ups: revisit tantivy if the [search index](engineering/decisions/library-text-search.md) proves too big or slow, and check WKWebView fast scrolling and real-app IPC timing on large libraries.

## Postponed

- [Kobo compatibility check](engineering/plans/kobo-compatibility-check.md): lets users check and report untested Kobo models. Postponed until users ask for support for models we haven't tested.
- Hardcover metadata: dropped in November 2026. On a 99-book library it filled about 6 real series that the current sources missed, its genres were noisy, and it needs an account and OAuth. Its descriptions are now covered by Apple Books and Google Books.
