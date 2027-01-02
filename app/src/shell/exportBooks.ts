// Exporting books as the Export Library dialog chose.
import { open, save } from "@tauri-apps/plugin-dialog";
import type { BookId, ExportRequest } from "../api/bindings";
import { exportBooks } from "../api/exports";
import type { RunBookOperation } from "../bookProgress";
import type { Notify } from "./notice";
import type { SetWork } from "./work";

/** Exports the selected books, or every book shown, as the Export Library
 * dialog chose: into one ZIP file or a folder. */
export async function runExport(
  ids: BookId[],
  request: ExportRequest,
  {
    runBookOperation,
    setWorking,
    notify,
  }: {
    runBookOperation: RunBookOperation;
    setWorking: SetWork;
    notify: Notify;
  },
) {
  const books = ids.length === 1 ? "1 book" : `${ids.length} books`;
  const date = new Date().toISOString().slice(0, 10);
  const destination = request.archive
    ? await save({
        title: `Export ${books}`,
        defaultPath: `Parallax Library ${date}.zip`,
        filters: [{ name: "ZIP file", extensions: ["zip"] }],
      })
    : await open({
        directory: true,
        title: `Export ${books} to a folder`,
      });
  if (typeof destination !== "string") return;
  notify(null);
  try {
    const exported = await runBookOperation("Exporting", (report) => {
      setWorking("exporting");
      return exportBooks(ids, destination, request, report);
    });
    const failed = exported.filter((s) => "Err" in s.result);
    const done = exported.length - failed.length;
    notify(
      failed.length
        ? {
            kind: "error",
            text: `Exported ${done} of ${exported.length}. ${failed[0].title}: ${"Err" in failed[0].result ? failed[0].result.Err : ""}`,
          }
        : {
            kind: "info",
            text: `Exported ${done === 1 ? "1 book" : `${done} books`} ${request.archive ? "to the ZIP file" : "to the folder"}.`,
          },
    );
  } catch (e) {
    notify({ kind: "error", text: String(e) });
  } finally {
    setWorking(null);
  }
}
