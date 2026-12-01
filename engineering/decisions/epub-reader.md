# EPUB reader architecture

Parallax uses the [Readest fork of foliate-js](../../vendor/foliate-js/VENDORED.md) for EPUB layout, navigation, and locations. The MIT-licensed fork carries macOS WebKit fixes and runs in the Tauri webview without a separate publication server or native rendering engine. Parallax owns the reader interface and keeps the desktop library and file access in Rust.

Each reader window accesses only its own book through scoped Tauri commands. The reader fetches individual archive entries and renders publisher content in isolated frames with scripts and remote loads blocked. The webview content policy, navigation restrictions, and Tauri command permissions enforce separate boundaries. The release-mode prototype confirmed that the content policy blocked the tested script and network paths and that reader windows lacked access to device commands.

## Evidence from November 7, 2026

- The prototype opened all 96 books in its local sample and rendered 6,563 sections. Median page turns took 105 ms, with 169 ms at the 95th percentile. The 288 tested CFI round trips returned to the same position.
- A 94.7 MB test book opened in 19–34 ms with per-entry access versus about 100 ms when passing the whole file. Page turns took about the same time.
- CFI positions are stored with section and text fallbacks. In local KEPUB conversions, ignoring Kobo’s wrapper markup let 1,794 of 1,804 test passages resolve. Only 22 of 31 stored device positions could be mapped through a fresh conversion. Kobo position sync therefore resolves against the exact KEPUB on the device (`parallax_epub::positions`, run on connect by `device::sync_reader_places`). A Kobo place (`chapter#kobo.x.y`) is turned into the text from that span onwards, which is found in the same chapter of the library EPUB and written as an element CFI in foliate's indexing; a reader place is found by its saved quote in the device KEPUB and written back as the span holding it, through the guarded device writer. Whichever side was read more than a minute later wins, and a place brought from the Kobo is dated by the Kobo's last-read time so the next connect doesn't send it back.

The prototype did not establish highlight offset mapping, VoiceOver behaviour, or wheel and trackpad feel. The [desktop integration suite](../../scripts/reader-e2e.mjs) now exercises the production reader on macOS WKWebView, Linux WebKitGTK, and Windows WebView2 in CI. The original survey, timings, and prototype are linked from the [engineering archive index](../README.md#historical-material).
