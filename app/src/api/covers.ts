// Finding, choosing, upscaling and showing covers.
import { convertFileSrc } from "@tauri-apps/api/core";
import type { BookId, DeviceBook, UpscaleProgress } from "./bindings";
import { coverSearchTag, read, write } from "./cached";
import { call, on } from "./ipc";
import type { Book } from "./library";

export const searchCovers = (id: BookId) =>
  read("cover_search", { id }, [coverSearchTag(id)], 10 * 60_000);
export const setCoverFromUrl = (id: BookId, url: string) =>
  write("cover_set_url", { id, url }, ["library"]);
export const setCoverFromFile = (id: BookId, path: string) =>
  write("cover_set_file", { id, path }, ["library"]);
export const resetCover = (id: BookId) =>
  write("cover_reset", { id }, ["library"]);

/** The size and rating of the cover sent to devices; null if there is none. */
export const coverInfo = (id: BookId) => call("cover_info", { id });
/** Whether this build has the upscaling model. */
export const upscaleAvailable = () => read("cover_upscale_available", {}, []);
/** Tiles the upscaler will run for these books, for estimating time left. */
export const upscaleTiles = (ids: BookId[]) =>
  call("cover_upscale_tiles", { ids });
/** Upscales without touching the book; null if already full size. `detailed`
 * picks the slower model. */
export const previewUpscale = (id: BookId, detailed = false) =>
  call("cover_upscale_preview", { id, detailed });
export const applyUpscale = (id: BookId, run: number) =>
  write("cover_upscale_apply", { id, run }, ["library"]);
/** Stops the running job and discards undecided previews. */
export const cancelUpscale = () => call("cover_upscale_cancel");
/** Stops the detailed model only, keeping the queue and its previews. */
export const cancelDetailedUpscale = () =>
  call("cover_upscale_cancel_detailed");
export const onUpscaleProgress = (handler: (p: UpscaleProgress) => void) =>
  on("upscale-progress", handler);

/** Dominant colour of each cover file; null where one can't be read. */
export const coverColors = (paths: string[]) => call("cover_colors", { paths });

/** URL for a cover thumbnail; `version` busts the webview cache after edits. */
export function coverSrc(book: Book): string | null {
  if (!book.cover) return null;
  const url = convertFileSrc(book.cover);
  // data: URLs (the browser dev mock) can't take a query string.
  return url.startsWith("data:")
    ? url
    : `${url}?v=${encodeURIComponent(book.modified_at)}`;
}

/** Use original library artwork for linked books. Covers are sent sized
 * and greyed for greyscale Kobos, so Nickel's thumbnail can be greyscale on
 * an otherwise colour cover. */
export function deviceCoverPath(
  book: DeviceBook,
  library?: Book,
): string | null {
  return library?.cover ?? book.cover ?? null;
}

export function deviceCoverSrc(
  book: DeviceBook,
  library?: Book,
): string | null {
  const path = deviceCoverPath(book, library);
  if (!path) return null;
  return path === library?.cover ? coverSrc(library) : convertFileSrc(path);
}
