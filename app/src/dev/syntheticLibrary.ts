// A large, repeatable library for the browser mock: `?books=10000`. It mirrors
// the Rust generator in crates/core/examples/large_library.rs closely enough
// to time the interface; `?onkobo=N` puts N of them on the mock device.
import type { LibraryBook } from "../api/bindings";
import { bookId, deviceSerial } from "./ids";

const ADJECTIVES =
  "Silent Crimson Lost Winter Hidden Broken Golden Last Pale Northern Burning Quiet Hollow Distant Iron Glass Salt Amber Forgotten Second".split(
    " ",
  );
const NOUNS =
  "Harbor Orchard Crown River Archive Garden Signal Tower Map Season Letters Road Empire Lantern Coast Library Machine Sister Kingdom Atlas".split(
    " ",
  );
const FIRST =
  "Ada Brandon Clara Dennis Elena Frank Grace Hugo Iris Jonas Kira Liam Maya Nils Olga Pavel".split(
    " ",
  );
const LAST =
  "Abbott Barrow Calder Delacroix Eriksen Farrow Garnet Hollis Ibarra Jansen Kovac Lindqvist Marlow Nakamura Okafor Pryce Quill Rosenthal Sato Thorne Underwood Vance Whitlock Yardley Zielinski".split(
    " ",
  );
const TAGS = [
  "Fantasy",
  "Science Fiction",
  "Mystery & Thriller",
  "Romance",
  "Classics",
  "History",
  "Poetry",
  "Horror",
  "Nonfiction",
  "sci-fi",
  "favourites",
  "to-reread",
  "book-club",
  "Literary Fiction",
];
const COLORS = [
  "#2f6f5e",
  "#8a3b2e",
  "#2e4a8a",
  "#7a5c1e",
  "#5b2e7a",
  "#1e6a7a",
  "#a44b6a",
  "#46603a",
];

/** Some series have names long enough to wrap their heading, so that rows of
 * different heights are there to window. */
const LONG_NAME =
  " and the Collected Chronicles of the Northern Kingdoms, Being a Complete and True Account in Many Volumes";

/** A small seeded generator, so every load builds the same library. */
function random(seed: number) {
  let s = seed;
  return (below: number) => {
    s = (s * 1103515245 + 12345) % 2147483648;
    return Math.floor((s / 2147483648) * below);
  };
}

function cover(title: string, i: number): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="600"><rect width="400" height="600" fill="${COLORS[i % COLORS.length]}"/><text x="32" y="260" font-family="Georgia" font-size="40" fill="#fff">${title.slice(0, 18)}</text></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export function syntheticBooks(
  count: number,
  template: LibraryBook,
): LibraryBook[] {
  const next = random(7);
  const authors = Math.max(20, Math.floor(count / 6));
  const books: LibraryBook[] = Array.from({ length: count }, (_, index) => {
    const id = index + 1;
    const a = next(authors);
    const author = `${FIRST[a % FIRST.length]} ${LAST[a % LAST.length]}${a >= 400 ? ` ${Math.floor(a / 400)}` : ""}`;
    const series =
      next(10) < 4
        ? `The ${ADJECTIVES[a % 20]} ${NOUNS[Math.floor(a / 3) % 20]}${a % 11 ? "" : LONG_NAME}`
        : null;
    const title = `${id % 3 === 0 ? "The " : ""}${ADJECTIVES[id % 20]} ${NOUNS[Math.floor(id / 20) % 20]} ${id}`;
    const hasCover = next(20) !== 0;
    const state = next(10);
    const added = `20${20 + (id % 6)}-${String(1 + (id % 12)).padStart(2, "0")}-${String(1 + (id % 28)).padStart(2, "0")}T10:00:00Z`;
    return {
      ...template,
      id: bookId(id),
      title,
      authors: [author],
      series,
      series_index: series ? String(1 + next(9)) : null,
      tags: Array.from({ length: next(4) }, () => TAGS[next(TAGS.length)]),
      description: `<p>${"A long journey across the coast, told by the people who stayed behind. ".repeat(4 + next(8))}</p>`,
      identifiers: [],
      contributors: [],
      pages: 100 + next(700),
      original_name: `${title}.epub`,
      has_cover: hasCover,
      cover: hasCover ? cover(title, id) : null,
      added_at: added,
      modified_at: added,
      annotations: next(20) === 0 ? 3 : 0,
      reading:
        state < 3
          ? {
              device_serial: deviceSerial("N000000000001"),
              status: state === 0 ? "finished" : "reading",
              percent: state === 0 ? 100 : 1 + next(98),
              last_read: added,
              time_spent_secs: 600,
              seen_at: added,
            }
          : null,
    };
  });
  // `just bench-ui` times the first render from here, leaving this out.
  performance.mark("synthetic-library");
  return books;
}
