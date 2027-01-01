// @vitest-environment jsdom
import { act, useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { ImportResult } from "../api/bindings";
import { ask } from "@tauri-apps/plugin-dialog";
import { applyArchiveSettings, archiveSettings } from "../api/exports";
import {
  importBooks,
  onWatchFolderFound,
  watchFolderAdded,
} from "../api/imports";
import { useBookProgress } from "../bookProgress";
import type { Notice } from "./notice";
import { book, later, renderHook } from "./testing";
import { useImports } from "./useImports";

type Drop = (event: { payload: { type: "drop"; paths: string[] } }) => void;
const window_ = vi.hoisted(() => ({ drop: null as Drop | null }));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (handler: Drop) => {
      window_.drop = handler;
      return () => {};
    },
  }),
}));
vi.mock("../api/imports");
vi.mock("../api/exports");
vi.mock("@tauri-apps/plugin-dialog");

const added = (path: string, id: number) =>
  ({
    path,
    outcome: {
      Ok: { kind: "added", book: book(id), possible_duplicate_of: null },
    },
  }) as unknown as ImportResult;
const failed = (path: string): ImportResult => ({
  path,
  outcome: { Err: "Damaged" },
});

let found: (paths: string[]) => void;

beforeEach(() => {
  vi.mocked(archiveSettings).mockReset().mockResolvedValue(0);
  vi.mocked(ask).mockReset();
  vi.mocked(importBooks).mockReset();
  vi.mocked(watchFolderAdded).mockReset().mockResolvedValue(undefined);
  vi.mocked(onWatchFolderFound).mockImplementation(async (handler) => {
    found = handler;
    return () => {};
  });
});

async function imports() {
  const review = vi.fn(async () => {});
  const refresh = vi.fn(async () => {});
  const { result } = await renderHook(() => {
    const [notice, notify] = useState<Notice | null>(null);
    const [operation, run, runInTurn] = useBookProgress();
    return {
      ...useImports({ runInTurn, refresh, review, notice, notify }),
      operation,
      run,
      notice,
      notify,
    };
  }, null);
  return { result, review };
}
const drop = (...paths: string[]) =>
  act(async () => window_.drop!({ payload: { type: "drop", paths } }));
const pathsAdded = () => vi.mocked(importBooks).mock.calls.map(([p]) => p);
/** Holds each import until it's given what came of it. */
function holdImports() {
  const held: ReturnType<typeof later<ImportResult[]>>[] = [];
  vi.mocked(importBooks).mockImplementation(() => {
    held.push(later());
    return held.at(-1)!.promise;
  });
  return (i: number, ...results: ImportResult[]) =>
    act(async () => held[i].resolve(results));
}

it("adds what's dropped or found during an import once it ends", async () => {
  const { result, review } = await imports();
  const finish = holdImports();
  await drop("a.epub");
  await drop("b.epub");
  await drop("c.epub", "notes.txt");
  await act(async () => found(["watched.epub"]));
  expect(pathsAdded()).toEqual([["a.epub"]]);

  await finish(0, failed("a.epub"));
  // One batch for what was dropped; the watched folder's is its own.
  expect(pathsAdded()).toEqual([["a.epub"], ["b.epub", "c.epub"]]);
  expect(result.current.importing).toBe(true);
  await finish(1, added("b.epub", 2), added("c.epub", 3));
  expect(watchFolderAdded).not.toHaveBeenCalled();
  await finish(2, added("watched.epub", 4));
  expect(watchFolderAdded).toHaveBeenCalledWith(["watched.epub"]);
  expect(result.current.importing).toBe(false);
  expect(result.current.notice).toEqual({
    kind: "info",
    text: "Added 3 books · couldn't read a.epub · skipped notes.txt, which Parallax can't add",
  });
  expect(review).toHaveBeenCalledTimes(3);
});

it("waits for books being removed or exported", async () => {
  const { result } = await imports();
  const finish = holdImports();
  const other = later<void>();
  let exporting!: Promise<void>;
  await act(async () => {
    exporting = result.current.run("Exporting", () => other.promise);
  });
  await drop("a.epub");
  expect(importBooks).not.toHaveBeenCalled();
  expect(result.current.operation?.label).toBe("Exporting");
  await act(async () => {
    other.resolve();
    await exporting;
    result.current.notify({ kind: "error", text: "Exported 1 of 2." });
  });
  expect(result.current.operation?.label).toBe("Adding");
  await finish(0, added("a.epub", 1));
  // The progress bar hid what went wrong, so it's said again.
  expect(result.current.notice).toEqual({
    kind: "error",
    text: "Exported 1 of 2. Added 1 book",
  });
});

it("says what it couldn't add along with what it did", async () => {
  const { result } = await imports();
  const finish = holdImports();
  await drop("a.epub");
  await drop("notes.txt");
  await finish(0, added("a.epub", 1));
  const choose = "Choose an EPUB, Kindle book, comic, or ZIP or 7z archive.";
  expect(result.current.notice).toEqual({
    kind: "error",
    text: `${choose} Added 1 book`,
  });
  // The next drop starts afresh.
  await drop("notes.txt");
  expect(result.current.notice).toEqual({ kind: "error", text: choose });
  vi.mocked(importBooks).mockRejectedValueOnce("Library unavailable");
  await drop("b.epub");
  expect(result.current.notice?.text).toBe("Library unavailable");
  expect(result.current.importing).toBe(false);
});

it("counts the files it skips, but not hidden ones or folders", async () => {
  const { result } = await imports();
  const finish = holdImports();
  await drop("/in/a.epub", "/in/.DS_Store", "/in/.hidden.txt", "/in/Comics");
  await finish(0, added("a.epub", 1));
  expect(result.current.notice?.text).toBe("Added 1 book");
  await drop("/in/b.epub", "/in/notes.txt", "/in/photo.jpg");
  await finish(1, added("b.epub", 2));
  expect(result.current.notice).toEqual({
    kind: "info",
    text: "Added 1 book · skipped 2 files Parallax can't add",
  });
});

it("keeps what other work said, and says when a waiting drop can't be added", async () => {
  const { result } = await imports();
  const finish = holdImports();
  await drop("a.epub");
  await drop("b.epub");
  await drop("notes.txt");
  await act(async () =>
    result.current.notify({
      kind: "info",
      text: "Exported 5 books to the folder.",
    }),
  );
  await finish(0, added("a.epub", 1));
  expect(result.current.notice).toEqual({
    kind: "info",
    text: "Exported 5 books to the folder. Added 1 book",
  });
  await finish(1, added("b.epub", 2));
  expect(result.current.notice).toEqual({
    kind: "error",
    text: "Exported 5 books to the folder. Choose an EPUB, Kindle book, comic, or ZIP or 7z archive. Added 2 books",
  });
});

it("asks about one archive's settings at a time, adding books meanwhile", async () => {
  const { result } = await imports();
  const finish = holdImports();
  vi.mocked(archiveSettings).mockResolvedValue(3);
  vi.mocked(applyArchiveSettings).mockResolvedValue(3);
  const answers = [later<boolean>(), later<boolean>()];
  vi.mocked(ask)
    .mockReturnValueOnce(answers[0].promise)
    .mockReturnValueOnce(answers[1].promise);
  await drop("one.zip");
  await drop("two.zip");
  await finish(0, added("a.epub", 1));
  expect(ask).toHaveBeenCalledTimes(1);
  await finish(1, added("b.epub", 2));
  // The first question is still open, and didn't hold up the second archive.
  expect(result.current.importing).toBe(false);
  expect(ask).toHaveBeenCalledTimes(1);

  await act(async () => answers[0].reject("No window"));
  expect(ask).toHaveBeenCalledTimes(2);
  await act(async () => answers[1].resolve(true));
  expect(applyArchiveSettings).toHaveBeenCalledWith("two.zip");
  expect(result.current.notice?.text).toBe(
    "No window · Using 3 settings from the file. Added 2 books",
  );
});
