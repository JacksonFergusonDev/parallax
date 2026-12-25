// Searching inside books: typed wrappers over the commands in
// src-tauri/src/search.rs, shaped as parallax-search serialises.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface SnippetPart {
  text: string;
  /** One of the words searched for. */
  hit: boolean;
}

export interface Passage {
  href: string;
  chapter: string | null;
  snippet: SnippetPart[];
  quote: string;
  fraction: number;
}

export interface BookHit {
  book_id: number;
  title: string;
  authors: string[];
  /** Passages that match; `passages` shows some of them. */
  matches: number;
  passages: Passage[];
}

export interface SearchResults {
  books: BookHit[];
  total_books: number;
  total_matches: number;
  /** Nothing had every word, so these have some of them. */
  relaxed: boolean;
  status: { books: number; indexed: number; failed: number };
}

export interface SearchOptions {
  /** Only this book, paging through its passages. */
  book?: number;
  offset?: number;
  limit?: number;
  passages?: number;
}

export interface IndexActivity {
  indexing: boolean;
  done: number;
  total: number;
  paused: boolean;
  error: string | null;
}

export const searchBooks = (query: string, options: SearchOptions = {}) =>
  invoke<SearchResults>("search_books", { query, options });
export const searchActivity = () => invoke<IndexActivity>("search_activity");
export const pauseIndexing = (paused: boolean) =>
  invoke<void>("search_pause", { paused });
export const onSearchIndex = (
  handler: (activity: IndexActivity) => void,
): Promise<UnlistenFn> =>
  listen<IndexActivity>("search-index", (e) => handler(e.payload));
