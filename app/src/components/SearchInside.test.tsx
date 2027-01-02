// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { SearchResults } from "../api/bindings";
import type { IndexActivity } from "../api/bindings";
import { SearchInside } from "./SearchInside";
import { bookId } from "../dev/ids";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  convertFileSrc: (path: string) => path,
}));
const listeners: ((event: { payload: unknown }) => void)[] = [];
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name, handler) => {
    listeners.push(handler);
    return () => {};
  }),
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
      book_id: bookId(7),
      title: "Tides",
      authors: ["A Writer"],
      matches: 3,
      passages: [passage("<img src=x onerror=alert(1)>"), passage("sea")],
    },
  ],
  total_books: 1,
  total_matches: 3,
  relaxed: false,
  status: { books: 2, indexed: 1, failed: 0, unavailable: 0 },
};

const idle: IndexActivity = {
  indexing: false,
  done: 0,
  total: 0,
  paused: false,
  busy: false,
  low_space: null,
  error: null,
  changes: 0,
};

describe("SearchInside", () => {
  let root: Root;
  let host: HTMLDivElement;
  const onClose = vi.fn();
  const calls = () => vi.mocked(invoke).mock.calls;
  const searches = () => calls().filter(([c]) => c === "search_books").length;
  let enabled: boolean;
  const activity = async (change: Partial<IndexActivity>) => {
    await act(async () => {
      for (const listener of listeners)
        listener({ payload: { ...idle, ...change } });
    });
    await act(async () => vi.runOnlyPendingTimersAsync());
  };
  /** Answers searches with `answer`, and everything else as before. */
  const searchAnswers = (answer: () => Promise<unknown>) => {
    const usual = vi.mocked(invoke).getMockImplementation()!;
    vi.mocked(invoke).mockImplementation((command, args) =>
      command === "search_books" ? answer() : usual(command, args),
    );
  };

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
    listeners.length = 0;
    enabled = true;
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === "search_activity") return idle;
      const info = {
        books: 1200,
        estimate_bytes: 480_000_000,
        index_bytes: 0,
      };
      if (command === "search_info") return { ...info, enabled };
      if (command === "search_set_enabled") {
        enabled = (args as { enabled: boolean }).enabled;
        return { ...info, enabled };
      }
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
    searchAnswers(() => Promise.reject("disk full"));
    await show();
    expect(host.querySelector("[role=alert]")?.textContent).toContain(
      "disk full",
    );
    searchAnswers(async () => results);
    await act(async () => button("Try again").click());
    await act(async () => vi.runOnlyPendingTimersAsync());
    expect(passages()).toHaveLength(2);
  });

  it("keeps what's typed when the app redraws it", async () => {
    await show();
    const input = host.querySelector("input")!;
    input.setSelectionRange(3, 3);
    await act(async () => {
      root.render(<SearchInside initial="sea" books={[]} onClose={() => {}} />);
    });
    expect([input.selectionStart, input.selectionEnd]).toEqual([3, 3]);
  });

  it("searches again only when a pass changed something", async () => {
    await show();
    await act(async () => button("Show more from this book").click());
    const before = searches();
    for (let pass = 0; pass < 3; pass++) {
      await activity({ indexing: true, total: 1 });
      await activity({});
    }
    expect(searches()).toBe(before);
    await activity({ changes: 1 });
    expect(searches()).toBe(before + 1);
    expect(passages()).toHaveLength(3);
  });

  it("says a search's result once, and not each book read", async () => {
    const spoken: string[] = [];
    const note = () => {
      const words = document.querySelector("[data-announcer]")?.textContent;
      if (words && words !== spoken.at(-1)) spoken.push(words);
    };
    const settle = async () => {
      await act(async () => vi.advanceTimersByTimeAsync(500));
      note();
    };
    await show();
    await settle();
    for (let done = 1; done < 4; done++) {
      await activity({ indexing: true, done, total: 4, changes: done });
      await settle();
    }
    await activity({ changes: 3 });
    await settle();
    expect(spoken).toEqual([
      "3 passages in 1 book",
      "Reading your books. Results may be incomplete.",
      "Finished reading your books.",
    ]);
    expect(host.querySelector("[role=status]")).toBeNull();
  });

  it("leaves Escape to an input method that is composing", async () => {
    await show();
    for (const init of [{ isComposing: true }, { keyCode: 229 }]) {
      await act(async () => {
        window.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Escape", ...init }),
        );
      });
    }
    expect(onClose).not.toHaveBeenCalled();
  });

  it("asks before indexing anything, with the room it will take", async () => {
    enabled = false;
    await show();
    expect(searches()).toBe(0);
    expect(host.textContent).toContain("1,200 books");
    expect(host.textContent).toContain("480 MB");
    await act(async () => button("Turn on").click());
    await act(async () => vi.runOnlyPendingTimersAsync());
    expect(calls()).toContainEqual(["search_set_enabled", { enabled: true }]);
    expect(passages()).toHaveLength(2);
  });

  it("says why books are missing", async () => {
    await show();
    await activity({ low_space: { free: 900_000_000, needed: 1_400_000_000 } });
    expect(host.textContent).toContain("900 MB free");
    expect(host.textContent).toContain("1.4 GB");
    searchAnswers(async () => ({
      ...results,
      status: { books: 3, indexed: 1, failed: 0, unavailable: 2 },
    }));
    await activity({ changes: 1 });
    expect(host.textContent).toContain("2 books’ files aren’t available.");
  });

  it("asks for words before showing anything", async () => {
    await show("");
    expect(host.textContent).toContain("Comics aren’t searched.");
    expect(passages()).toHaveLength(0);
  });
});
