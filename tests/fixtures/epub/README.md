# EPUB fixtures

- `minimal.epub` is a short synthetic book generated for Parallax. `minimal-v4.kepub.epub` is the untouched output of kepubify 4.0.4 from that book. It exercises bookmarks and highlights on an existing copy of a book after the converter upgrade.
- `span-renumber.epub` uses the same book with a `textarea` inside a paragraph in chapter two. `span-renumber-v4.kepub.epub` is the output of kepubify 4.0.4. Kepubify 5.0.0 no longer wraps the textarea's text in a Kobo span. The address `c2.xhtml#kobo.1.3` still exists after conversion but points to a different sentence. The update test checks that Parallax keeps the device file when that happens.
