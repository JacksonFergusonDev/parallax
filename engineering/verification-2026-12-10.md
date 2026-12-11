# December 10, 2026 verification

Tests ran on main `f1a80d7` and the PR revisions below, on macOS 27.2.1 arm64. Physical checks used a Kobo Libra 2 over USB, firmware 4.38.23852, database schema 174, and disposable books in isolated Parallax libraries. These results apply to the revisions tested.

## PR and release checks

| Check | Result |
| --- | --- |
| [#57 native sync preview](https://github.com/JacksonFergusonDev/parallax/pull/57), `7614c36` | The first sweep passed the loopback mock-client test, including selection, collection membership, stable revisions on retry, metadata edits, chapter text in the served KEPUB, empty acknowledgement, and shutdown. The CLI read the downloaded KEPUB. A later session blocked binding the local listener, and both protocol fixtures passed there. Physical Wi-Fi transfer remains open. |
| [#58 EPUBCheck](https://github.com/JacksonFergusonDev/parallax/pull/58), `e9e16b1` | Reviewed EPUB 2 and EPUB 3 fixtures. The conformance job passed both source-and-export tests. A local rerun could not fetch the validator and had no Java runtime. [CI job](https://github.com/JacksonFergusonDev/parallax/actions/runs/47034607744/job/144007551837) |
| [#59 kepubify 5](https://github.com/JacksonFergusonDev/parallax/pull/59), `1fdbec1` | Verified the v5 sidecar checksum. The first sweep passed 14 send tests and skipped the FAT32 image test. Focused tests passed for reading place, exact highlight range, comic conversion, and refusing an in-place update when a span resolves to different text. Remove and resend still restores the old chapter address without validating it against the new file. Physical results are below. |
| [#60 KOReader history](https://github.com/JacksonFergusonDev/parallax/pull/60), `1a19e55` | Two Rust tests and two Reading view tests passed. CLI JSON on the reference Libra 2 still showed Nickel statistics when KOReader was absent. Import from a KOReader-equipped device and persistence after restart still need verification. |
| [Release dry run](https://github.com/JacksonFergusonDev/parallax/actions/runs/48669190168), `f1a80d7` | The build jobs passed and the signed updater manifest listed 12 targets. Verified the macOS DMG checksum, universal application architectures, application signature, and arm64 CLI archive checksum. The packaged CLI identified the Libra 2, imported a test EPUB, converted it, and read the KEPUB. The isolated Mac installation and reader launch, Linux and Windows installation, and physical packaged transfer remain open. |
| [Desktop reader and cover review](https://github.com/JacksonFergusonDev/parallax/actions/runs/48648261701), `f1a80d7` | The frontend built, 10 cover review and progress tests passed, and main's WebView CI was green. The local WebView harness timed out with macOS service connection errors. Local Core ML inference produced no result before it was stopped. The released 0.1.3 app opened from a temporary re-signed copy, but used the existing library and was closed before interacting with any books or settings. Keyboard and focus, window sizes, cover review and persistence, VoiceOver, and physical trackpad behavior remain open. |

The remaining platform and device work is tracked in the [maintainer handoff](../PROGRESS.md), [Kobo checklist](hardware-checks.md), and [Kindle checklist](kindle-hardware-checks.md). Authenticated Metron lookup remains open.

## Reading places and annotations on the Libra 2

- **Kepubify 4.0.4 to desktop.** The owner reported Paragraph 2.20 as the first complete paragraph and 22% read. On #59, reconciliation saved the reader at Paragraph 2.20 and 22%. The full Paragraph 2.22 highlight and `Basic note` matched, including the full range in the desktop EPUB.
- **Kepubify 5.0.0 to desktop.** The Kobo page began with the previous paragraph's ending and showed Paragraph 3.14 as the first complete paragraph. Reconciliation saved Paragraph 3.14 at 37% and imported the page bookmark. The first highlight attempt left no highlight in Kobo's database. After the owner reapplied the highlight and verified it survived reopening the book, Parallax imported all of Paragraph 3.17 and mapped it to the full paragraph in the desktop EPUB.
- **Desktop to kepubify 5.0.0.** Seeded the disposable library through the reader-position API at Paragraph 4.12 and 55%. After reconciliation and eject, the Kobo opened to Chapter 4, page 2 of 12. Paragraph 4.7 was the first complete paragraph, and the owner confirmed that Paragraph 4.12 was on the same page. This verified page-level resume on Nickel. Visual highlight rendering and keyboard navigation in the desktop reader were outside this pass.

## Books missing after eject

The original v4 baseline book, **Parallax verification — Long (v4 baseline)**, opened and synced successfully. After a later reconnect during the fresh v5 test, its KEPUB and Kobo `content` row were missing. The owner reported no removal, and Parallax's device history contained the sends and no removal for this book. The earlier v4 highlight and note stayed in Parallax as a saved copy. The surviving fresh v5 book had a different filename and EPUB identifier. The cause of the original v4 disappearance is still open.

To retest, the owner sent two unrelated books from a separate disposable library. **Verification Tide Almanac (v4)** opened and survived a reconnect before the second book was sent. It remained indexed with SHA-256 `7492feb8c18882935059ae535ac0ab4fd9262df7906dfc4887b143973048fa94` throughout the Orchard Journal trials.

| Orchard Journal trial | Verified before eject | Verified after reconnect |
| --- | --- | --- |
| kepubify 5, `library send`, generated filename, CLI eject | Send recorded success. | Absent from the mounted volume and Kobo database. |
| kepubify 5, `library send --no-eject`, generated filename, Finder eject | Read the device file, checked ZIP CRCs and title, and measured SHA-256 `2338d6abc9d7c5cefd9b3471953a5201f6c8be42c9894aac724ef317d1b57318`. | The owner saw no import screen or library entry. The file and database row were absent. |
| kepubify 4, `library send --no-eject`, same generated filename, Finder eject | Measured SHA-256 `41652978dc44dfbfcf594184da9dde25196d80ba64f99e6a3ad04a9561a0fd59`. | The file and database row were absent. |
| Same kepubify 4 bytes, `send --no-eject`, short filename, Finder eject | Same SHA-256 as the previous row. | The owner saw the import. `KEpub/Orchard.kepub.epub` retained its checksum and Nickel indexed it as `application/x-kobo-epub+zip` under the full title. |

The generated path was `KEpub/Verification Orchard Journal (v5) - Emery Park.kepub.epub`. The `v5` suffix is literal book metadata and was deliberately retained in every Orchard trial. Both CLI send paths use the same file-transfer method, but the library send also associates the copied file with a library book. The short-name test changed both the destination path and the CLI entry point. It establishes a working path for identical bytes on this Kobo. It leaves the exact trigger and the connection to the original v4 disappearance unresolved.

### Recreate the disposable source books

Run this from the checkout at `f1a80d7`. It reuses the [minimal EPUB fixture](../tests/fixtures/epub/minimal.epub) and gives each book its own title, author, identifier, and chapter text. Import the two files into a new scratch Parallax library. Use [#59](https://github.com/JacksonFergusonDev/parallax/pull/59) at `1fdbec1` for controlled comparisons, selecting kepubify 4.0.4 or 5.0.0 with `PARALLAX_KEPUBIFY`. Use `--no-eject` to record the destination checksum before making a separate eject in Finder. Check the file and the matching `content.ContentID` again after reconnect.

```sh
work=$(mktemp -d)
python3 - "$work" <<'PY'
from pathlib import Path
import sys
from zipfile import ZipFile

output = Path(sys.argv[1])
source = Path('tests/fixtures/epub/minimal.epub')
original_uid = b'5a1f0e8e-0000-4000-8000-000000000001'
books = [
    ('tide', 'Verification Tide Almanac (v4)', 'Avery West', b'5a1f0e8e-0000-4000-8000-000000000041', (
        'At low tide, a narrow bar of stones connects the inlet to the island.',
        'A north wind drives the water against the wharf. The current turns before sunset.',
    )),
    ('orchard', 'Verification Orchard Journal (v5)', 'Emery Park', b'5a1f0e8e-0000-4000-8000-000000000051', (
        'The pear trees flowered late after a week of frost.',
        'In autumn the orchard smells of fallen apples and woodsmoke.',
    )),
]
for name, title, author, uid, chapters in books:
    with ZipFile(source) as template, ZipFile(output / f'{name}.epub', 'w') as book:
        for entry in template.infolist():
            data = template.read(entry)
            if entry.filename in ('content.opf', 'toc.ncx'):
                data = data.replace(original_uid, uid)
                data = data.replace(b'Parallax Test Book', title.encode()).replace(b'Test Author', author.encode())
            if entry.filename in ('c1.xhtml', 'c2.xhtml'):
                number = int(entry.filename[1])
                data = (
                    f'<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head>'
                    f'<body><h1>Chapter {number}</h1><p>{chapters[number - 1]}</p></body></html>'
                ).encode()
            book.writestr(entry, data)
PY
```

### Next checks

1. **Hold the send path and bytes constant.** Export Orchard Journal, convert it once, and make two byte-identical local copies named `Verification Orchard Journal (v5) - Emery Park.kepub.epub` and `Orchard.kepub.epub`. Send each through the same `parallax-cli send --no-eject` command on the same PR build. Use one destination at a time and verify that both file and database entry are absent before each run. Use only disposable copies and the guarded removal commands for cleanup. Record the checksum on the device before Finder eject, whether Nickel reports an import, and file and database presence after reconnect. Repeat in reverse order to check whether the result tracks the path or the order of the imports.
2. **Follow the result.** If the failure follows the path, vary filename length and punctuation separately with the same payload, then repeat the smallest failing case with a second disposable EPUB. If both names behave the same through `send`, compare `send` with `library send` at the same long path and checksum. Trace the device history and library-link side effects around eject. Check whether the event recurs on the reference Kobo with the same cable and eject procedure before comparing another firmware or host.
3. **Close the upgrade checks independently.** Identify the scope of the disappearance before signing off on transfers. Keep existing on-device paths intact if a filename policy changes because those paths form Kobo content IDs. Add a focused regression check once the failure is understood. Separately fix remove and resend so an old span is restored only when it can be tied to the same text, and repeat K2–K5 on the patched revision before marking them complete.
