// Adding books from files: chosen, dropped on the window, or new in the watched
// folder (src-tauri/src/watch.rs).
import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import {
  importBooks,
  onWatchFolderFound,
  watchFolderAdded,
} from "../api/imports";
import type { ImportResult } from "../api/bindings";
import type { RunBookOperation } from "../bookProgress";
import { addedIds, failedFiles } from "../importReview";
import { BOOK_EXTENSIONS, isBookFile, summarizeImport } from "../library";
import { offerArchiveSettings } from "./archiveSettings";
import type { Notice, Notify } from "./notice";
import type { ReviewQueue } from "./useReviewQueue";

interface Batch {
  paths: string[];
  from: "files" | "comic folder" | "watched folder";
}

/** Files among `paths` that can't be added. Leaves out hidden files and what
 * looks like a folder, as you didn't mean to add those. */
const unsupported = (paths: string[]) =>
  paths
    .map((path) => path.split(/[/\\]/).pop() ?? path)
    .filter(
      (name) =>
        !isBookFile(name) &&
        /\.[a-z][a-z0-9]*$/i.test(name) &&
        !/^(\.|thumbs\.db$|desktop\.ini$)/i.test(name),
    );

const summarizeSkipped = (names: string[]) =>
  names.length === 1
    ? `skipped ${names[0]}, which Parallax can't add`
    : `skipped ${names.length} files Parallax can't add`;

export function useImports({
  runInTurn,
  refresh,
  review,
  notice,
  notify,
}: {
  runInTurn: RunBookOperation;
  refresh: () => Promise<void>;
  review: ReviewQueue["add"];
  /** What's shown now: other work can have its say meanwhile. */
  notice: Notice | null;
  notify: Notify;
}) {
  const [importing, setImporting] = useState(false);
  /** Files are being dragged over the window. */
  const [dragging, setDragging] = useState(false);
  const latestNotice = useRef(notice);
  useEffect(() => {
    latestNotice.current = notice;
  });

  const tell = useCallback(
    (notice: Notice | null) => {
      latestNotice.current = notice;
      notify(notice);
    },
    [notify],
  );

  /** Adds one batch and returns what came of each file. */
  const importBatch = useCallback(
    async ({ paths, from }: Batch) => {
      const comicFolder = from === "comic folder";
      const files = comicFolder ? paths : paths.filter(isBookFile);
      if (files.length === 0)
        throw "Choose an EPUB, Kindle book, comic, or ZIP or 7z archive.";
      const results = await runInTurn("Adding", async (report) => {
        setImporting(true);
        try {
          return await importBooks(files, comicFolder, report);
        } finally {
          setImporting(false);
        }
      });
      return { files, results };
    },
    [runInTurn],
  );

  // One batch at a time, from wherever it comes: what arrives while another is
  // being added waits, as it does for books being removed or exported.
  const queue = useRef<{ waiting: Batch[]; adding: boolean }>({
    waiting: [],
    adding: false,
  });
  /** Settled once every question about an archive's settings is answered: they
   * come one at a time, and adding books doesn't wait for them. */
  const questions = useRef(Promise.resolve());
  const add = useCallback(
    async (batch: Batch) => {
      const { waiting } = queue.current;
      const last = waiting.at(-1);
      // Files that can't be added stay apart, so you're told.
      if (
        last?.from === batch.from &&
        batch.from !== "comic folder" &&
        batch.paths.some(isBookFile)
      )
        last.paths.push(...batch.paths);
      else waiting.push({ ...batch, paths: [...batch.paths] });
      if (queue.current.adding) return;
      queue.current.adding = true;
      tell(null);
      // Said together, as each batch's progress covers what was said before it.
      const added: ImportResult[] = [];
      const skipped: string[] = [];
      const others: Notice[] = [];
      let said: Notice | null = null;
      const say = () => {
        const other = latestNotice.current;
        if (other && other !== said) others.push(other);
        const summary = [
          ...(added.length ? [summarizeImport(added)] : []),
          ...(skipped.length ? [summarizeSkipped(skipped)] : []),
        ];
        said = {
          kind: others.some((o) => o.kind === "error") ? "error" : "info",
          text: [...new Set([...others.map((o) => o.text), ...summary])]
            .join(" · ")
            .replaceAll(". · ", ". "),
        };
        tell(said);
      };
      try {
        for (let next; (next = waiting.shift());) {
          try {
            // Without any it can add, that's what the error says instead.
            if (next.from === "files" && next.paths.some(isBookFile))
              skipped.push(...unsupported(next.paths));
            const { files, results } = await importBatch(next);
            added.push(...results);
            say();
            await refresh();
            void review(addedIds(results), failedFiles(results));
            if (next.from === "files")
              questions.current = questions.current.then(async () => {
                const used = await offerArchiveSettings(files).catch(
                  (e): Notice => ({ kind: "error", text: String(e) }),
                );
                if (!used) return;
                // Alongside what was added, unless something else has been
                // said since.
                if (latestNotice.current === said) {
                  others.push(used);
                  say();
                } else tell(used);
              });
            if (next.from === "watched folder") {
              const done = results.flatMap((r) =>
                "Ok" in r.outcome ? [r.path] : [],
              );
              if (done.length)
                await watchFolderAdded(done).catch(console.error);
            }
          } catch (e) {
            others.push({ kind: "error", text: String(e) });
            say();
          }
        }
      } finally {
        queue.current.adding = false;
      }
    },
    [importBatch, tell, refresh, review],
  );

  useEffect(() => {
    const unlisten = onWatchFolderFound(
      (paths) => void add({ paths, from: "watched folder" }),
    );
    return () => {
      void unlisten.then((f) => f());
    };
  }, [add]);

  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const { type } = event.payload;
      if (type === "over" || type === "enter") setDragging(true);
      else if (type === "leave") setDragging(false);
      else if (type === "drop") {
        setDragging(false);
        void add({ paths: event.payload.paths, from: "files" });
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [add]);

  const chooseFiles = useCallback(async () => {
    const picked = await open({
      multiple: true,
      filters: [{ name: "Books and archives", extensions: BOOK_EXTENSIONS }],
    });
    if (picked)
      void add({
        paths: Array.isArray(picked) ? picked : [picked],
        from: "files",
      });
  }, [add]);

  const chooseComicFolder = async () => {
    const folder = await open({
      directory: true,
      title: "Choose one comic volume",
    });
    if (typeof folder === "string")
      void add({ paths: [folder], from: "comic folder" });
  };

  return { importing, dragging, chooseFiles, chooseComicFolder };
}
