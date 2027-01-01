import { describe, expect, it } from "vitest";
import type { Highlight } from "./api/bindings";
import type { Book } from "./api/library";
import {
  copyText,
  filterRows,
  highlightRows,
  NO_FILTERS,
  readerPlace,
  sortRows,
  sourcesLabel,
} from "./highlights";
import { mockHighlights } from "./dev/highlightsMock";
import { bookId } from "./dev/ids";

const book = (id: number, title: string, author: string) =>
  ({ id, title, authors: [author] }) as Book;

const library = [
  book(3, "Dune", "Frank Herbert"),
  book(4, "Paradise Lost", "John Milton"),
  book(5, "Pride and Prejudice", "Jane Austen"),
  book(7, "Warbreaker", "Brandon Sanderson"),
];

const rows = highlightRows(mockHighlights(""), library);
const keys = (found: typeof rows) => found.map((r) => r.highlight.key);

describe("highlights", () => {
  it("leaves out highlights of books that are gone", () => {
    expect(highlightRows(mockHighlights(""), library.slice(0, 1))).toHaveLength(
      2,
    );
  });

  it("searches text, notes, titles and authors", () => {
    const search = (s: string) =>
      keys(filterRows(rows, { ...NO_FILTERS, search: s }));
    expect(search("MIND-KILLER herbert")).toEqual(["mock:1"]);
    expect(search("funny")).toEqual(["mock:4"]);
    expect(search("austen")).toEqual(["mock:3", "mock:4"]);
    expect(search("fear austen")).toEqual([]);
  });

  it("filters by book, source, colour and notes", () => {
    const find = (f: Partial<typeof NO_FILTERS>) =>
      keys(filterRows(rows, { ...NO_FILTERS, ...f }));
    expect(find({ book: bookId(5) })).toEqual(["mock:3", "mock:4"]);
    expect(find({ source: "parallax" })).toEqual([
      "mock:1",
      "mock:3",
      "mock:6",
    ]);
    expect(find({ color: "blue" })).toEqual(["mock:3"]);
    expect(find({ notes: true })).toEqual(["mock:1", "mock:4", "mock:6"]);
  });

  it("sorts newest first, or by book in reading order", () => {
    expect(keys(sortRows(rows, "newest"))[0]).toBe("mock:6");
    expect(keys(sortRows(rows, "book"))).toEqual([
      "mock:1",
      "mock:2",
      "mock:6",
      "mock:3",
      "mock:4",
      "mock:5",
    ]);
    const undated = highlightRows(
      [{ ...mockHighlights("")[0], key: "u", created: null } as Highlight],
      library,
    );
    expect(keys(sortRows([...undated, ...rows], "newest")).at(-1)).toBe("u");
  });

  it("copies the passage, the note and where it's from", () => {
    expect(copyText(rows[0])).toBe(
      "I must not fear. Fear is the mind-killer.\n\nThe litany. Compare with the film.\n\nFrom Dune, Frank Herbert",
    );
  });

  it("names every place a highlight was made", () => {
    expect(sourcesLabel(["kobo"])).toBe("Kobo");
    expect(sourcesLabel(["kobo", "kindle", "parallax"])).toBe(
      "Kobo, Kindle and Parallax",
    );
  });

  it("gives the reader a place only when one is known", () => {
    expect(readerPlace(mockHighlights("")[1])).toBeUndefined();
    const place = mockHighlights("")[0];
    expect(readerPlace(place)).toMatchObject({ href: "c1.xhtml" });
    expect(
      readerPlace({
        ...place,
        place: { href: "comic-page/2", cfi: null, quote: null, fraction: 0 },
      }),
    ).toEqual({ href: "comic-page/2", fraction: 0 });
  });
});
