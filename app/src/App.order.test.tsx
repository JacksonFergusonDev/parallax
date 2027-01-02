// @vitest-environment jsdom
// `library_list` runs off the main thread, so its reply can come back after
// that of a later change. An older list must not put old details back.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import App from "./App";
import { goodreadsMatches } from "./api/goodreads";
import { listBooks, updateBook } from "./api/library";
import { readCache } from "./readCache";
import type { Book } from "./api/library";
import { bookId } from "./dev/ids";

let drop: (event: unknown) => void;
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {},
  invoke: vi.fn(),
  isTauri: vi.fn(() => false),
  convertFileSrc: (path: string) => `asset:${path}`,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (handler: (event: unknown) => void) => {
      drop = handler;
      return () => {};
    },
  }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  ask: vi.fn(),
  message: vi.fn(),
  open: vi.fn(),
  save: vi.fn(),
}));

const book = (title: string) =>
  ({
    id: 1,
    title,
    authors: ["Author"],
    contributors: [],
    series: null,
    series_index: null,
    tags: [],
    identifiers: [],
    pages: null,
    format: "epub",
    kind: "book",
    direction: "ltr",
    original_name: "b.epub",
    file_size: 1,
    has_cover: false,
    added_at: "2026-01-01T00:00:00Z",
    modified_at: "2026-01-01T00:00:00Z",
    cover: null,
  }) as unknown as Book;

/** The library in the backend, and replies held back to arrive later. */
let title: string;
let hold: boolean;
let held: (() => void)[];
/** Answers now with what's there now, or keeps that answer for later. */
function reply<T>(value: T): Promise<T> {
  if (!hold) return Promise.resolve(value);
  return new Promise((resolve) => held.push(() => resolve(value)));
}

const match = () => ({
  1: {
    goodreads_id: title,
    shelf: "read",
    rating: null,
    date_read: null,
    shelves: [],
  },
});

beforeEach(() => {
  (
    globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
  ).IS_REACT_ACT_ENVIRONMENT = true;
  localStorage.clear();
  readCache.clear();
  title = "Old title";
  hold = false;
  held = [];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === "library_list") return reply([book(title)]);
    if (command === "goodreads_matches") return reply(match());
    if (command === "library_update") {
      title = (args as { edit: { title: string } }).edit.title;
      return book(title);
    }
    if (command === "library_import") return [];
    if (command === "list_devices") return [];
    if (command === "setting_get") return null;
    if (command === "cover_info") return null;
    if (command === "library_book_detail")
      return {
        contributors: [],
        language: null,
        publisher: null,
        published: null,
        description: null,
        identifiers: [],
        words: null,
      };
    return new Promise(() => {});
  });
});
afterEach(() => vi.restoreAllMocks());

/** Releases held replies, the newest first if asked, and lets them land. */
async function release(newestFirst = false) {
  hold = false;
  const replies = held.splice(0);
  if (newestFirst) replies.reverse();
  for (const send of replies) send();
  await new Promise((r) => setTimeout(r));
}

describe("replies out of order", () => {
  it("asks again for a list requested before a change", async () => {
    hold = true;
    const older = listBooks();
    const olderMatches = goodreadsMatches();
    await Promise.resolve();
    hold = false;
    await updateBook(bookId(1), { title: "New title" } as never);
    await release();
    expect((await older)[0].title).toBe("New title");
    expect((await olderMatches)[bookId(1)]?.goodreads_id).toBe("New title");
  });

  it("gives an older request the newer list when that arrives first", async () => {
    hold = true;
    const older = listBooks();
    await Promise.resolve();
    hold = false;
    await updateBook(bookId(1), { title: "New title" } as never);
    hold = true;
    const newer = listBooks();
    await Promise.resolve();
    await release(true);
    expect((await newer)[0].title).toBe("New title");
    expect((await older)[0].title).toBe("New title");
  });

  it("keeps a saved title and unsaved text when an older list arrives", async () => {
    const view = document.body.appendChild(document.createElement("div"));
    const root: Root = createRoot(view);
    await act(async () => root.render(<App />));
    const card = () => view.querySelector<HTMLElement>(".card")!;
    await act(async () => card().click());
    const input = (label: string) =>
      [...view.querySelectorAll<HTMLLabelElement>(".panel-slot label")]
        .find((l) => l.textContent?.startsWith(label))!
        .querySelector("input")!;
    const type = (label: string, text: string) =>
      act(async () => {
        const field = input(label);
        Object.getOwnPropertyDescriptor(
          HTMLInputElement.prototype,
          "value",
        )!.set!.call(field, text);
        field.dispatchEvent(new Event("input", { bubbles: true }));
      });

    // Adding files reloads the library; hold that reply.
    hold = true;
    await act(async () =>
      drop({ payload: { type: "drop", paths: ["/a.epub"] } }),
    );
    await type("Title", "New title");
    hold = false;
    await act(async () =>
      [...view.querySelectorAll<HTMLButtonElement>(".panel-slot button")]
        .find((b) => b.textContent?.startsWith("Save"))!
        .click(),
    );
    await type("Series", "Not saved yet");
    await act(() => release());

    expect(card().getAttribute("aria-label")).toContain("New title");
    expect(input("Title").value).toBe("New title");
    expect(input("Series").value).toBe("Not saved yet");
    await act(async () => root.unmount());
    view.remove();
  });
});
