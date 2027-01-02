// Highlights and notes, from devices and Parallax.
import { readCache } from "../readCache";
import type { BookId, HighlightFormat } from "./bindings";
import { peek, read } from "./cached";
import { call, on } from "./ipc";

export const highlightsList = () =>
  read("highlights_list", {}, ["library", "highlights"]);
export const peekHighlights = () => peek("highlights_list", {});
/** Reads them again: reader windows make highlights this window can't see. */
export const refreshHighlights = () => {
  readCache.invalidate("highlights");
  return highlightsList();
};
/** Writes the highlights named by `keys`, or all of them, to `path`. */
export const highlightsExport = (
  format: HighlightFormat,
  path: string,
  keys: string[] | null,
) => call("highlights_export", { format, path, keys });

/** A reader window made, changed or removed a highlight. */
export const onHighlightsChanged = (handler: () => void) =>
  on("highlights-changed", () => {
    readCache.invalidate("library", "highlights");
    handler();
  });
export const bookHighlights = (id: BookId) => call("book_highlights", { id });
export const annotationsList = (id: BookId) =>
  read("annotations_list", { id }, ["library"]);
/** Writes Markdown or JSON to `path`; returns how many annotations. */
export const annotationsExport = (
  id: BookId,
  format: "markdown" | "json",
  path: string,
) => call("annotations_export", { id, format, path });
