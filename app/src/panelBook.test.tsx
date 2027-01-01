// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { usePanelBook, type PanelBook } from "./panelBook";
import { readCache } from "./readCache";
import type { BookDetail, CoverInfo } from "./api/bindings";
import type { Book } from "./api/library";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const book = (id: number, title = `Book ${id}`) => ({ id, title }) as Book;
const size = (height: number): CoverInfo => ({
  width: 100,
  height,
  quality: "low",
});
const detail = (id: number): BookDetail => ({
  contributors: [],
  language: "en",
  publisher: `Press ${id}`,
  published: "2020-01-01",
  description: `<p>Description for ${id}</p>`,
  identifiers: [{ scheme: "isbn", value: `978000000000${id}` }],
  words: 50_000,
});

describe("usePanelBook", () => {
  let root: Root;
  let seen: PanelBook | null;
  let pendingCover: Map<number, (info: CoverInfo | null) => void>;

  const Probe = ({ book }: { book: Book | null }) => {
    seen = usePanelBook(book);
    return null;
  };
  const select = (b: Book | null) =>
    act(async () => root.render(<Probe book={b} />));
  const answer = (id: number, info: CoverInfo | null) =>
    act(async () => pendingCover.get(id)?.(info));

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    readCache.clear();
    vi.useFakeTimers();
    pendingCover = new Map();
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation((command, args) => {
      const id = (args as { id: number }).id;
      if (command === "library_book_detail") return Promise.resolve(detail(id));
      return new Promise((resolve) => pendingCover.set(id, resolve));
    });
    root = createRoot(document.createElement("div"));
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
  });

  it("opens with the size and on-demand details already there", async () => {
    await select(book(1));
    expect(seen).toBeNull();
    await answer(1, size(800));
    expect(seen?.book.id).toBe(1);
    expect(seen?.cover?.height).toBe(800);
    expect(seen?.book.description).toBe("<p>Description for 1</p>");
    expect(seen?.book.publisher).toBe("Press 1");
  });

  it("caches fetched details and invalidates them when the library changes", async () => {
    await select(book(1));
    await answer(1, size(800));
    await select(null);
    await select(book(1));
    await answer(1, size(800));
    const detailCalls = () =>
      vi
        .mocked(invoke)
        .mock.calls.filter(([cmd]) => cmd === "library_book_detail").length;
    expect(detailCalls()).toBe(1);

    readCache.invalidate("library");
    await select(null);
    await select(book(1));
    await answer(1, size(800));
    expect(detailCalls()).toBe(2);
  });

  it("keeps the previous book until the next one's size is known", async () => {
    await select(book(1));
    await answer(1, size(800));
    await select(book(2));
    expect(seen?.book.id).toBe(1);
    expect(seen?.cover?.height).toBe(800);
    await answer(2, size(1700));
    expect(seen?.book.id).toBe(2);
    expect(seen?.cover?.height).toBe(1700);
    expect(seen?.book.publisher).toBe("Press 2");
  });

  it("ignores a slow answer for a book no longer selected", async () => {
    await select(book(1));
    await select(book(2));
    const stale = pendingCover.get(1);
    await answer(2, size(1700));
    await act(async () => stale?.(size(800)));
    expect(seen?.cover?.height).toBe(1700);
  });

  it("opens anyway when the library is busy, and fills in later", async () => {
    await select(book(1));
    await act(async () => void vi.advanceTimersByTime(200));
    expect(seen?.book.id).toBe(1);
    expect(seen?.cover).toBeNull();
    await answer(1, size(800));
    expect(seen?.cover?.height).toBe(800);
  });

  it("shows edits to the open book without waiting", async () => {
    await select(book(1));
    await answer(1, size(800));
    await select(book(1, "Renamed"));
    expect(seen?.book.title).toBe("Renamed");
    expect(seen?.cover?.height).toBe(800);
  });

  it("forgets the book when nothing is selected", async () => {
    await select(book(1));
    await answer(1, size(800));
    await select(null);
    expect(seen).toBeNull();
    await select(book(2));
    expect(seen).toBeNull();
  });

  it("keeps saved details intact when a slim library_list refresh follows", async () => {
    await select(book(1));
    await answer(1, size(800));
    const saved = {
      ...book(1, "Saved"),
      contributors: [{ name: "Translator", role: "trl" }],
      language: "fr",
      publisher: "Updated Press",
      published: "2024-01-01",
      description: "<p>Updated</p>",
      identifiers: [{ scheme: "isbn", value: "9781111111111" }],
      words: 60_000,
    } as Book;
    await select(saved);
    await answer(1, size(800));
    expect(seen?.book.description).toBe("<p>Updated</p>");
    expect(seen?.book.contributors).toEqual([
      { name: "Translator", role: "trl" },
    ]);

    // Subsequent library_list refresh replaces the book with a slim summary.
    await select(book(1, "Saved"));
    expect(seen?.book.description).toBe("<p>Updated</p>");
    expect(seen?.book.publisher).toBe("Updated Press");
    expect(seen?.book.contributors).toEqual([
      { name: "Translator", role: "trl" },
    ]);
  });

  it("lets explicit null on a full book override previously cached detail", async () => {
    await select(book(1));
    await answer(1, size(800));
    expect(seen?.book.description).toBe("<p>Description for 1</p>");

    const cleared = {
      ...book(1),
      contributors: [],
      language: null,
      publisher: null,
      published: null,
      description: null,
      identifiers: [],
      words: null,
    } as Book;
    await select(cleared);
    expect(seen?.book.description).toBeNull();
    expect(seen?.book.publisher).toBeNull();
    expect(seen?.book.words).toBeNull();
  });
});
