// Adding books: from files, calibre and the watched folder.
import type { BookId } from "./bindings";
import { write } from "./cached";
import { call, on, progressArgs, type ReportBookProgress } from "./ipc";

export const importBooks = (
  paths: string[],
  comicFolder?: boolean,
  report?: ReportBookProgress,
) =>
  write(
    "library_import",
    { paths, ...(comicFolder ? { comicFolder } : {}), ...progressArgs(report) },
    ["library", "plans"],
  );

export const reviewBooks = (ids: BookId[]) => call("library_review", { ids });
export const calibreDefaultLibrary = () => call("calibre_default_library");
export const calibrePreview = (path: string) =>
  call("calibre_preview", { path });
export const calibreImport = (path: string, report?: ReportBookProgress) =>
  // Reads the calibre library only.
  write("calibre_import", { path, ...progressArgs(report) }, [
    "library",
    "plans",
  ]);

/** New books found in the watched folder (src-tauri/src/watch.rs). */
export const onWatchFolderFound = (handler: (paths: string[]) => void) =>
  on("watch-folder-found", handler);
/** Tells the app these watched-folder files are in the library, so it can
 * move them to the Trash if Settings says to. */
export const watchFolderAdded = (paths: string[]) =>
  call("watch_folder_added", { paths });
