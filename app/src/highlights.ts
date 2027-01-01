// Searching, filtering and sorting the Highlights view. The rules match
// `select_highlights` in crates/library, which the CLI uses.
import type {
  BookId,
  Highlight,
  HighlightSource,
  ReaderPlace,
} from "./api/bindings";
import type { Book } from "./api/library";

export const SOURCE_NAMES: Record<HighlightSource, string> = {
  kobo: "Kobo",
  kindle: "Kindle",
  parallax: "Parallax",
};

/** "Kobo and Parallax". */
export function sourcesLabel(sources: HighlightSource[]) {
  const names = sources.map((s) => SOURCE_NAMES[s]);
  const last = names.pop() ?? "";
  return names.length ? `${names.join(", ")} and ${last}` : last;
}

/** A highlight with its book, ready to search and sort. */
export interface Row {
  highlight: Highlight;
  book: Book;
  /** Text, note, title and authors, lower case. */
  words: string;
  /** Sortable, or empty when nothing dated it. */
  date: string;
}

/** Highlights of books that are no longer in `library` are left out. */
export function highlightRows(items: Highlight[], library: Book[]): Row[] {
  const books = new Map(library.map((b) => [b.id, b]));
  return items.flatMap((highlight) => {
    const book = books.get(highlight.book_id);
    if (!book) return [];
    const words = [highlight.text, highlight.note, book.title, ...book.authors]
      .filter(Boolean)
      .join("\n")
      .toLowerCase();
    // Kobo writes a space where RFC 3339 has a T.
    const date = (highlight.created ?? highlight.modified ?? "").replace(
      " ",
      "T",
    );
    return [{ highlight, book, words, date }];
  });
}

export interface Filters {
  search: string;
  book: BookId | null;
  source: HighlightSource | null;
  color: string | null;
  notes: boolean;
}

export const NO_FILTERS: Filters = {
  search: "",
  book: null,
  source: null,
  color: null,
  notes: false,
};

export type Sort = "newest" | "book";

export function filterRows(rows: Row[], filters: Filters): Row[] {
  const terms = filters.search.toLowerCase().split(/\s+/).filter(Boolean);
  return rows.filter(
    ({ highlight: h, words }) =>
      (filters.book === null || h.book_id === filters.book) &&
      (filters.source === null || h.sources.includes(filters.source)) &&
      (filters.color === null || h.color === filters.color) &&
      (!filters.notes || h.note !== null) &&
      terms.every((t) => words.includes(t)),
  );
}

const titles = new Intl.Collator(undefined, { sensitivity: "base" });

function byBook(a: Row, b: Row) {
  return (
    titles.compare(a.book.title, b.book.title) ||
    a.book.id - b.book.id ||
    a.highlight.position - b.highlight.position ||
    a.highlight.key.localeCompare(b.highlight.key)
  );
}

export function sortRows(rows: Row[], sort: Sort): Row[] {
  return [...rows].sort(
    sort === "book"
      ? byBook
      : (a, b) =>
          (a.date < b.date ? 1 : a.date > b.date ? -1 : 0) || byBook(a, b),
  );
}

/** What Copy puts on the clipboard. */
export function copyText({ highlight, book }: Row) {
  const from = [book.title, book.authors.join(", ")].filter(Boolean).join(", ");
  return [highlight.text, highlight.note, `From ${from}`]
    .filter(Boolean)
    .join("\n\n");
}

export function readerPlace(h: Highlight): ReaderPlace | undefined {
  if (!h.place) return undefined;
  const { href, cfi, quote, fraction } = h.place;
  return {
    href,
    cfi: cfi ?? undefined,
    quote: quote ?? undefined,
    fraction: fraction ?? undefined,
  };
}
