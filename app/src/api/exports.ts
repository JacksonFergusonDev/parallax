// Exporting books, and the settings an archive carries.
import type { BookId, ExportRequest } from "./bindings";
import { inTurn } from "./saves";
import { call, progressArgs, type ReportBookProgress } from "./ipc";

/** Exports books, with their edits and covers, to a ZIP archive or folder. */
export const exportBooks = (
  ids: BookId[],
  destination: string,
  request: ExportRequest,
  report?: ReportBookProgress,
) =>
  call("library_export", {
    ids,
    destination,
    request,
    ...progressArgs(report),
  });
/** How many settings an archive exported from Parallax carries. */
export const archiveSettings = (path: string) =>
  call("archive_settings", { path });
/** Uses an exported archive's settings in place of yours. */
export const applyArchiveSettings = (path: string) =>
  inTurn(() => call("archive_use_settings", { path }));
