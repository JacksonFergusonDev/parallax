// Browser-only stand-in for the search index. Never part of the app bundle.
// ?indexing shows a library part way through being read, ?searcherror a search
// that fails, ?searchoff searching turned off, ?lowspace a full disk and
// ?unavailable books whose files are missing.
import type { Book } from "../api";
import type {
  BookHit,
  IndexActivity,
  SearchInfo,
  SearchOptions,
  SearchResults,
  SnippetPart,
} from "../bookSearch";

const LINES = [
  "The lighthouse keeper never slept on stormy nights, and the sea kept its own counsel.",
  "“Call me when the tide turns,” she said, and went down to the harbor alone.",
  "Every map of the city was wrong in the same place, which is how he found the door.",
  "It was the sort of morning that makes people believe the winter is over, très calme.",
  "Nobody remembers the first letter, only that it arrived during the long night.",
];

const fold = (text: string) =>
  text.normalize("NFKD").replace(/[̀-ͯ]/g, "").toLowerCase();

function snippet(line: string, words: string[]): SnippetPart[] {
  return line
    .split(/([\p{L}\p{N}]+)/u)
    .filter(Boolean)
    .map((text) => ({
      text,
      hit: words.some((w) => fold(text).startsWith(w)),
    }));
}

export function mockSearch(library: () => Book[], params: URLSearchParams) {
  let paused = false;
  let enabled = !params.has("searchoff");
  const indexing = params.has("indexing");
  const activity = (): IndexActivity => ({
    indexing: indexing && !paused,
    done: indexing ? 7 : 0,
    total: indexing ? library().length : 0,
    paused,
    busy: false,
    low_space: params.has("lowspace")
      ? { free: 640_000_000, needed: 1_006_000_000 }
      : null,
    error: null,
    changes: 0,
  });
  const info = (): SearchInfo => {
    const books = library().filter((b) => b.format !== "cbz").length;
    return {
      enabled,
      books,
      estimate_bytes: books * 330_000,
      index_bytes: enabled ? books * 328_000 : 0,
    };
  };
  const search = (query: string, options: SearchOptions): SearchResults => {
    if (params.has("searcherror"))
      throw "search index error: disk I/O error (mock)";
    const words = fold(query).match(/[\p{L}\p{N}]+/gu) ?? [];
    const readable = library().filter((b) => b.format !== "cbz");
    const hits: BookHit[] = !words.length
      ? []
      : readable.flatMap((book, i) => {
          if (options.book !== undefined && book.id !== options.book) return [];
          // Each book has a few of the lines, and more the earlier it comes.
          const lines = Array.from(
            { length: i % 4 === 0 ? 9 : (i % 3) + 1 },
            (_, n) => LINES[(i + n) % LINES.length],
          ).filter((line) => words.every((w) => fold(line).includes(w)));
          if (!lines.length) return [];
          const skip = options.book === undefined ? 0 : (options.offset ?? 0);
          return [
            {
              book_id: book.id,
              title: book.title,
              authors: book.authors,
              matches: lines.length,
              passages: lines
                .slice(skip, skip + (options.passages ?? 3))
                .map((line, n) => ({
                  href: "one.xhtml",
                  chapter: `Chapter ${n + skip + 1}`,
                  snippet: snippet(line, words),
                  quote: line,
                  fraction: (n + skip + 1) / 12,
                })),
            },
          ];
        });
    const from = options.book === undefined ? (options.offset ?? 0) : 0;
    return {
      books: hits.slice(from, from + (options.limit ?? 20)),
      total_books: hits.length,
      total_matches: hits.reduce((sum, h) => sum + h.matches, 0),
      relaxed: false,
      status: {
        books: readable.length,
        indexed:
          indexing || params.has("lowspace")
            ? Math.min(7, readable.length)
            : readable.length - (params.has("unavailable") ? 2 : 0),
        failed: 0,
        unavailable: params.has("unavailable") ? 2 : 0,
      },
    };
  };
  return (command: string, args: Record<string, unknown>) => {
    switch (command) {
      case "search_books":
        return search(args.query as string, args.options as SearchOptions);
      case "search_info":
        return info();
      case "search_set_enabled":
        enabled = args.enabled as boolean;
        return info();
      case "search_activity":
        return activity();
      case "search_pause":
        paused = args.paused as boolean;
        return null;
    }
  };
}
