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
import type { RunBookOperation } from "../bookProgress";
import { addedIds, failedFiles } from "../importReview";
import { BOOK_EXTENSIONS, isBookFile, summarizeImport } from "../library";
import { offerArchiveSettings } from "./archiveSettings";
import type { Notify } from "./notice";
import type { ReviewQueue } from "./useReviewQueue";

export function useImports({
  runBookOperation,
  refresh,
  review,
  notify,
}: {
  runBookOperation: RunBookOperation;
  refresh: () => Promise<void>;
  review: ReviewQueue["add"];
  notify: Notify;
}) {
  const [importing, setImporting] = useState(false);
  /** Files are being dragged over the window. */
  const [dragging, setDragging] = useState(false);

  const doImport = useCallback(
    async (paths: string[], comicFolder = false, offerSettings = true) => {
      const files = comicFolder ? paths : paths.filter(isBookFile);
      if (files.length === 0) {
        notify({
          kind: "error",
          text: "Choose an EPUB, Kindle book, comic, or ZIP or 7z archive.",
        });
        return;
      }
      notify(null);
      try {
        const results = await runBookOperation("Adding", async (report) => {
          setImporting(true);
          try {
            return await importBooks(files, comicFolder, report);
          } finally {
            setImporting(false);
          }
        });
        notify({ kind: "info", text: summarizeImport(results) });
        await refresh();
        void review(addedIds(results), failedFiles(results));
        if (offerSettings && !comicFolder)
          void offerArchiveSettings(files, notify);
        return results;
      } catch (e) {
        notify({ kind: "error", text: String(e) });
      }
    },
    [notify, refresh, review, runBookOperation],
  );

  // Books from the watched folder are added like dropped ones, one batch at
  // a time; ones that arrive mid-import wait for it to finish.
  const watched = useRef<{ waiting: string[]; adding: boolean }>({
    waiting: [],
    adding: false,
  });
  const addWatched = useCallback(async () => {
    const queue = watched.current;
    if (queue.adding || queue.waiting.length === 0) return;
    queue.adding = true;
    const paths = queue.waiting.splice(0);
    try {
      const results = await doImport(paths, false, false);
      const done = (results ?? [])
        .filter((r) => "Ok" in r.outcome)
        .map((r) => r.path);
      if (done.length) await watchFolderAdded(done).catch(console.error);
    } finally {
      queue.adding = false;
      if (queue.waiting.length) void addWatched();
    }
  }, [doImport]);
  useEffect(() => {
    const unlisten = onWatchFolderFound((paths) => {
      watched.current.waiting.push(...paths);
      void addWatched();
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [addWatched]);

  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const { type } = event.payload;
      if (type === "over" || type === "enter") setDragging(true);
      else if (type === "leave") setDragging(false);
      else if (type === "drop") {
        setDragging(false);
        doImport(event.payload.paths);
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [doImport]);

  const chooseFiles = useCallback(async () => {
    const picked = await open({
      multiple: true,
      filters: [{ name: "Books and archives", extensions: BOOK_EXTENSIONS }],
    });
    if (picked) doImport(Array.isArray(picked) ? picked : [picked]);
  }, [doImport]);

  const chooseComicFolder = async () => {
    const folder = await open({
      directory: true,
      title: "Choose one comic volume",
    });
    if (typeof folder === "string") void doImport([folder], true);
  };

  return { importing, dragging, chooseFiles, chooseComicFolder };
}
