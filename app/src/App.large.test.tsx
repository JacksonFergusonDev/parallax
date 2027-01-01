// @vitest-environment jsdom
// A large library: only what's near the screen is rendered, and selecting,
// searching and grouping still cover every book. jsdom has no layout, so the
// sizes the grid and list would measure are given here.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import App from "./App";
import { setPlatformForTest } from "./platform";
import { collator } from "./sort";
import { readCache } from "./readCache";
import type { Book } from "./api/library";
import { bookId } from "./dev/ids";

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
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  ask: vi.fn(),
  message: vi.fn(),
  open: vi.fn(),
  save: vi.fn(),
}));

const COUNT = 5000;
const books: Book[] = Array.from({ length: COUNT }, (_, i) => ({
  id: bookId(i + 1),
  title: `Book ${String(i + 1).padStart(5, "0")}`,
  authors: ["Author"],
  series: i % 2 ? `Series ${String(i % 400).padStart(3, "0")}` : null,
  series_index: null,
  tags: [],
  language: null,
  publisher: null,
  published: null,
  description: null,
  identifiers: [],
  words: null,
  pages: null,
  pages_estimated: true,
  original_name: "b.epub",
  file_size: 1,
  format: "epub",
  kind: "book",
  direction: "ltr",
  has_cover: false,
  custom_cover: false,
  cover_upscaled: false,
  added_at: "2026-01-01T00:00:00Z",
  modified_at: "2026-01-01T00:00:00Z",
  cover: null,
}));

let view: HTMLDivElement;
let root: Root;

beforeEach(async () => {
  (
    globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
  ).IS_REACT_ACT_ENVIRONMENT = true;
  setPlatformForTest("macos");
  localStorage.clear();
  readCache.clear();
  vi.mocked(invoke).mockImplementation(async (command: string) => {
    if (command === "library_list") return books;
    if (command === "list_devices") return [];
    if (command === "goodreads_matches") return {};
    if (command === "setting_get") return null;
    return new Promise(() => {});
  });
  const realStyle = window.getComputedStyle.bind(window);
  vi.spyOn(window, "getComputedStyle").mockImplementation((element) => {
    const grid = element.classList.contains("grid");
    if (!grid) return realStyle(element);
    return {
      display: "grid",
      gridTemplateColumns: "148px 148px 148px 148px",
      rowGap: "22px",
      paddingTop: "8px",
      marginTop: "0px",
      marginBottom: "0px",
    } as CSSStyleDeclaration;
  });
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(
    function (this: Element) {
      return this.matches(".scroll") && !this.closest("[hidden]") ? 700 : 0;
    },
  );
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      const scroller = this.closest(".scroll");
      const top = !scroller || scroller === this ? 0 : -scroller.scrollTop;
      const height = this.matches(".card")
        ? 278
        : this.matches(".list-row")
          ? 64
          : 0;
      return { top, height } as DOMRect;
    },
  );
  view = document.body.appendChild(document.createElement("div"));
  root = createRoot(view);
  await act(async () => root.render(<App />));
});

afterEach(async () => {
  await act(async () => root.unmount());
  view.remove();
  vi.restoreAllMocks();
});

const library = () =>
  view.querySelector<HTMLElement>('[role="tabpanel"][aria-label="Library"]')!;
const cards = () => [...library().querySelectorAll<HTMLElement>(".card")];
const titles = () => cards().map((c) => c.getAttribute("aria-label"));
const scroller = () => library().querySelector<HTMLElement>(".scroll")!;
const click = (element: Element, init: MouseEventInit = {}) =>
  act(async () => {
    element.dispatchEvent(new MouseEvent("click", { bubbles: true, ...init }));
  });
const scrollTo = (top: number) =>
  act(async () => {
    scroller().scrollTop = top;
    scroller().dispatchEvent(new Event("scroll"));
  });
const button = (text: string) =>
  [...view.querySelectorAll("button")].find((b) =>
    b.textContent?.trim().startsWith(text),
  )!;
const selectedCount = () =>
  view.textContent?.match(/(\d+) selected/)?.[1] ?? "0";
const search = (text: string) =>
  act(async () => {
    const input = view.querySelector<HTMLInputElement>(".search")!;
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });

describe("a large library", () => {
  it("renders a few rows of covers, following the scroll position", async () => {
    expect(cards().length).toBeGreaterThan(0);
    expect(cards().length).toBeLessThan(60);
    expect(titles()[0]).toContain("Book 00001");
    // Row 500 of 4 columns at 300px a row starts with book 2001.
    await scrollTo(500 * 300);
    expect(cards().length).toBeLessThan(60);
    expect(titles().some((t) => t?.includes("Book 02001"))).toBe(true);
    expect(titles().some((t) => t?.includes("Book 00001"))).toBe(false);
    await scrollTo(1250 * 300);
    expect(titles().at(-1)).toContain("Book 05000");
  });

  it("shift-clicks a range across rows that were never rendered together", async () => {
    await click(cards()[0]);
    await scrollTo(500 * 300);
    const end = cards().find((c) =>
      c.getAttribute("aria-label")?.includes("Book 02001"),
    )!;
    await click(end, { shiftKey: true });
    expect(selectedCount()).toBe("2001");
    await click(end, { metaKey: true });
    expect(selectedCount()).toBe("2000");
  });

  it("selects every book, rendered or not", async () => {
    await act(async () => {
      document.body.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "a",
          metaKey: true,
          bubbles: true,
        }),
      );
    });
    expect(selectedCount()).toBe(String(COUNT));
    await scrollTo(900 * 300);
    expect(
      cards().every((c) => c.getAttribute("aria-pressed") === "true"),
    ).toBe(true);
  });

  // Ordering thousands of books takes a while, so only a changed list should.
  it("doesn't reorder the library to select, switch tabs or clear", async () => {
    await act(async () => {
      const sort = library().querySelector<HTMLSelectElement>(
        '[aria-label="Sort by"]',
      )!;
      sort.value = "author";
      sort.dispatchEvent(new Event("change", { bubbles: true }));
    });
    // `compare` is a getter on the prototype; count reads of it from here on.
    const real = collator.compare;
    const compare = vi.fn(() => real);
    Object.defineProperty(collator, "compare", {
      get: compare,
      configurable: true,
    });
    await click(cards()[0]);
    await click(cards()[3], { shiftKey: true });
    await click(button("Reading"));
    await click(button("Library"));
    expect(compare).not.toHaveBeenCalled();
    Reflect.deleteProperty(collator, "compare");
  });

  it("keeps the focused book rendered when it scrolls far away", async () => {
    const card = cards()[1];
    await act(async () => card.focus());
    await scrollTo(800 * 300);
    expect(card.isConnected).toBe(true);
    expect(document.activeElement).toBe(card);
  });

  it("keeps the one selected book rendered when it scrolls far away", async () => {
    const card = cards()[1];
    await click(card);
    await scrollTo(800 * 300);
    expect(card.isConnected).toBe(true);
  });

  it("returns to the selected book, far off screen, when Escape closes its details", async () => {
    const card = cards()[1];
    await click(card);
    await scrollTo(800 * 300);
    await act(async () => {
      document.body.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
    });
    expect(selectedCount()).toBe("0");
    expect(card.getAttribute("aria-pressed")).toBe("false");
    expect(card.isConnected).toBe(true);
    expect(document.activeElement).toBe(card);
  });

  it("searches every book, and shows the one match", async () => {
    await search("book 04999");
    expect(titles()).toEqual(["Book 04999 by Author"]);
    await search("");
    expect(cards().length).toBeLessThan(60);
  });

  it("shows the results when a search shortens the list from far down", async () => {
    await scrollTo(1200 * 300);
    // Every title containing "00": far fewer rows than before, still over 200.
    await search("00");
    expect(titles().at(-1)).toContain("Book 05000");
    expect(cards().length).toBeLessThan(60);
  });

  it("keeps its place and covers while another tab shows", async () => {
    await scrollTo(500 * 300);
    const before = cards();
    await click(button("Reading"));
    await click(button("Library"));
    expect(scroller().scrollTop).toBe(500 * 300);
    expect(cards()).toEqual(before);
  });

  it("windows series shelves", async () => {
    await click(button("Group by series"));
    const shelves = () => library().querySelectorAll(".series-shelf");
    expect(shelves().length).toBeGreaterThan(0);
    expect(shelves().length).toBeLessThan(5);
    expect(cards().length).toBeLessThan(80);
    await scrollTo(100_000);
    expect(shelves().length).toBeLessThan(8);
    expect(cards().length).toBeGreaterThan(0);
  });

  it("windows list rows and says how many there are", async () => {
    await click(button("List"));
    const rows = () => library().querySelectorAll(".list-row:not(.header)");
    expect(rows().length).toBeLessThan(60);
    expect(
      library()
        .querySelector(".book-list [data-window-rows]")!
        .getAttribute("aria-label"),
    ).toBe(`${COUNT.toLocaleString()} books`);
    expect(library().querySelector("[aria-rowcount], [role=rowgroup]")).toBe(
      null,
    );
    await scrollTo((COUNT - 10) * 64);
    expect([...rows()].at(-1)?.textContent).toContain("Book 05000");
  });
});

// Whether to window goes by the size of the library, so a filter that leaves a
// couple of hundred books doesn't draw them all.
describe("a short result in a library of 1,000", () => {
  beforeEach(async () => {
    const normal = vi.mocked(invoke).getMockImplementation()!;
    vi.mocked(invoke).mockImplementation((command, args) =>
      command === "library_list"
        ? Promise.resolve(books.slice(0, 1000))
        : normal(command, args),
    );
    await act(async () => root.unmount());
    readCache.clear();
    root = createRoot(view);
    await act(async () => root.render(<App />));
  });

  const selectAll = () =>
    act(async () => {
      document.body.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "a",
          metaKey: true,
          bubbles: true,
        }),
      );
    });

  it("draws only the cards near the screen that weren't there", async () => {
    const before = new Set(cards());
    // Books 00100 to 00199 and a few others with "001" in title or series.
    await search("book 001");
    const drawn = cards().filter((c) => !before.has(c));
    expect(drawn.length).toBeGreaterThan(0);
    expect(drawn.length).toBeLessThan(60);
    expect(cards().length).toBeLessThan(60);
    expect(library().querySelector(".grid")!.getAttribute("aria-label")).toBe(
      "114 books",
    );
  });

  it("selects, shift-clicks and keeps focus across a short result", async () => {
    await search("book 001");
    await selectAll();
    expect(selectedCount()).toBe("114");
    await click(cards()[0], { metaKey: true });
    expect(selectedCount()).toBe("113");
    await click(cards()[0]);
    const first = cards()[0];
    await act(async () => first.focus());
    await scrollTo(100 * 300);
    expect(document.activeElement).toBe(first);
    await click(cards().at(-1)!, { shiftKey: true });
    expect(selectedCount()).toBe("114");
    await search("");
    expect(cards().length).toBeLessThan(60);
  });

  it("shows one book, a part-filled row, nothing, and everything again", async () => {
    await scrollTo(200 * 300);
    await search("book 00999");
    expect(titles()).toEqual(["Book 00999 by Author"]);
    expect(library().querySelector(".grid")!.getAttribute("aria-label")).toBe(
      "1 book",
    );
    await search("book 0099");
    expect(titles()).toHaveLength(11);
    await search("no such book");
    expect(cards()).toHaveLength(0);
    expect(view.textContent).toContain("No books match");
    await search("");
    await scrollTo(249 * 300);
    expect(titles().at(-1)).toContain("Book 01000");
    expect(cards().length).toBeLessThan(60);
  });

  it("windows the shelves and rows of a short grouped result", async () => {
    await click(button("Group by series"));
    await search("book 001");
    expect(cards().length).toBeGreaterThan(0);
    expect(cards().length).toBeLessThan(80);
    await click(button("List"));
    const rows = library().querySelectorAll(".list-row:not(.header)");
    expect(rows.length).toBeLessThan(60);
  });
});

describe("a Kobo with many books", () => {
  const onKobo = () =>
    view.querySelector<HTMLElement>('[role="tabpanel"][aria-label="On Kobo"]')!;

  beforeEach(async () => {
    const normal = vi.mocked(invoke).getMockImplementation()!;
    const device = {
      kind: "kobo",
      mount: "/kobo",
      serial: "test",
      model: "Kobo",
      firmware: "4.38.23697",
      capabilities: { native_collections: true, series: true },
      read_only: null,
      transport: "drive",
      unavailable: null,
      tested: true,
    };
    const held = books.slice(0, 600).map((b) => ({
      id: `file:///mnt/onboard/${b.id}.epub`,
      title: b.title,
      author: "Author",
      path: `${b.id}.epub`,
      sideloaded: true,
      series: null,
      series_number: null,
      read_status: "unread",
      percent_read: 0,
      last_read: null,
      reading_time_secs: null,
      added: null,
      file_size: 1,
      collections: [],
      cover: null,
    }));
    vi.mocked(invoke).mockImplementation((command, args) => {
      if (command === "list_devices") return Promise.resolve([device]);
      if (command === "device_books") return Promise.resolve(held);
      if (command === "list_collections") return Promise.resolve([]);
      if (command === "books_on_device") return Promise.resolve([]);
      return normal(command, args);
    });
    await act(async () => root.unmount());
    readCache.clear();
    root = createRoot(view);
    await act(async () => root.render(<App />));
    // Its button also says how many books are on it.
    await click(button("On Kobo"));
  });

  it("renders only the covers and rows near the screen", async () => {
    const cards = () => onKobo().querySelectorAll(".card");
    expect(cards().length).toBeGreaterThan(0);
    expect(cards().length).toBeLessThan(60);
    await click(
      [...onKobo().querySelectorAll("button")].find(
        (b) => b.textContent?.trim() === "List",
      ) ?? onKobo().querySelector('[aria-label="List view"]')!,
    );
    const rows = () => onKobo().querySelectorAll(".list-row:not(.header)");
    expect(rows().length).toBeGreaterThan(0);
    expect(rows().length).toBeLessThan(60);
  });
});
