// Searching inside books.
import type { IndexActivity, SearchOptions } from "./bindings";
import { call, on } from "./ipc";

export const searchBooks = (query: string, options: SearchOptions = {}) =>
  call("search_books", { query, options });
export const searchActivity = () => call("search_activity");
export const pauseIndexing = (paused: boolean) =>
  call("search_pause", { paused });
export const onSearchIndex = (handler: (activity: IndexActivity) => void) =>
  on("search-index", handler);
export const searchInfo = () => call("search_info");
/** Turning it off deletes the index. */
export const setSearchInside = (enabled: boolean) =>
  call("search_set_enabled", { enabled });
