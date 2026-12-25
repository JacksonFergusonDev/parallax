// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { SearchResults } from "../bookSearch";
import { SearchInside } from "./SearchInside";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  convertFileSrc: (path: string) => path,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const passage = (text: string) => ({
  href: "c1.xhtml",
  chapter: "Chapter 1",
  snippet: [
    { text: "the ", hit: false },
    { text, hit: true },
  ],
  quote: `the ${text}`,
  fraction: 0.25,
});

const results: SearchResults = {
  books: [
    {
      book_id: 7,
      title: "Tides",
      authors: ["A Writer"],
      matches: 3,
      passages: [passage("<img src=x onerror=alert(1)>"), passage("sea")],
    },
  ],
  total_books: 1,
  total_matches: 3,
  relaxed: false,
  status: { books: 2, indexed: 1, failed: 0 },
};

describe("SearchInside", () => {
  let root: Root;
  let host: HTMLDivElement;
  const onClose = vi.fn();
  const calls = () => vi.mocked(invoke).mock.calls;

  const show = async (initial = "sea") => {
    await act(async () => {
      root.render(
        <SearchInside initial={initial} books={[]} onClose={onClose} />,
      );
    });
    await act(async () => vi.runOnlyPendingTimersAsync());
  };
  const press = (target: Element | Window, key: string) =>
    act(async () => {
      target.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true }),
      );
    });
  const passages = () => [
    ...host.querySelectorAll<HTMLButtonElement>(".inside-passage"),
  ];
  const button = (name: string) =>
    [...host.querySelectorAll("button")].find((b) =>
      b.textContent?.startsWith(name),
    )!;

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    vi.useFakeTimers();
    vi.mocked(invoke).mockReset();
    onClose.mockReset();
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === "search_activity")
        return {
          indexing: false,
          done: 0,
          total: 0,
          paused: false,
          error: null,
        };
      if (command !== "search_books") return null;
      const { options } = args as { options: { book?: number } };
      return options.book === undefined
        ? results
        : {
            ...results,
            books: [{ ...results.books[0], passages: [passage("tide")] }],
          };
    });
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    vi.useRealTimers();
  });

  it("shows book text only as text, and says what isn't read yet", async () => {
    await show();
    expect(host.querySelector("mark")?.textContent).toBe(
      "<img src=x onerror=alert(1)>",
    );
    expect(host.querySelector("img")).toBeNull();
    expect(host.textContent).toContain("3 passages in 1 book");
    expect(host.textContent).toContain("1 book is still to be read.");
  });

  it("opens the reader at the passage chosen", async () => {
    await show();
    await act(async () => passages()[1].click());
    expect(calls()).toContainEqual([
      "reader_open",
      {
        id: 7,
        place: { href: "c1.xhtml", quote: "the sea", fraction: 0.25 },
      },
    ]);
  });

  it("moves between passages with the arrows and closes on Escape", async () => {
    await show();
    const input = host.querySelector("input")!;
    input.focus();
    await press(input, "ArrowDown");
    expect(document.activeElement).toBe(passages()[0]);
    await press(passages()[0], "ArrowDown");
    expect(document.activeElement).toBe(passages()[1]);
    await press(passages()[1], "ArrowUp");
    await press(passages()[0], "ArrowUp");
    expect(document.activeElement).toBe(input);
    await press(window, "Escape");
    expect(onClose).toHaveBeenCalled();
  });

  it("adds a book's further passages", async () => {
    await show();
    await act(async () => button("Show more from this book").click());
    expect(passages()).toHaveLength(3);
    expect(calls()).toContainEqual([
      "search_books",
      { query: "sea", options: { book: 7, offset: 2, passages: 10 } },
    ]);
  });

  it("says when a search fails and can try again", async () => {
    vi.mocked(invoke).mockRejectedValue("disk full");
    await show();
    expect(host.querySelector("[role=alert]")?.textContent).toContain(
      "disk full",
    );
    vi.mocked(invoke).mockResolvedValue(results);
    await act(async () => button("Try again").click());
    await act(async () => vi.runOnlyPendingTimersAsync());
    expect(passages()).toHaveLength(2);
  });

  it("asks for words before showing anything", async () => {
    await show("");
    expect(host.textContent).toContain("Comics aren’t searched.");
    expect(passages()).toHaveLength(0);
  });
});
