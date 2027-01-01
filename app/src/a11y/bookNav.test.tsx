// @vitest-environment jsdom
// 2D arrow-key navigation and roving tabindex across cover grid, list view,
// series shelves, device view and >200-book windowed libraries.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import App from "../App";
import { setPlatformForTest } from "../platform";
import { readCache } from "../readCache";
import type { DeviceBook } from "../api/bindings";
import type { Book } from "../api/library";
import { violations } from "./axe";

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

function makeBooks(count: number): Book[] {
  return Array.from({ length: count }, (_, i) => ({
    id: i + 1,
    title: `Book ${String(i + 1).padStart(4, "0")}`,
    authors: ["Author"],
    series: i < 5 ? "Alpha" : i < 9 ? "Beta" : null,
    series_index: i < 9 ? String((i % 5) + 1) : null,
    tags: [],
    pages: 200,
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
}

function makeDeviceBooks(count: number): DeviceBook[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `file:///mnt/onboard/${i + 1}.epub`,
    title: `Device Book ${String(i + 1).padStart(4, "0")}`,
    author: "Author",
    path: `${i + 1}.epub`,
    sideloaded: true,
    series: null,
    series_number: null,
    read_status: "unread",
    percent_read: 0,
    last_read: null,
    reading_time_secs: null,
    added: "2026-01-01T00:00:00Z",
    file_size: 1,
    collections: [],
    cover: null,
  }));
}

describe("2D arrow-key navigation between books", () => {
  let view: HTMLDivElement;
  let root: Root;

  const setup = async (count: number, withDevice = false) => {
    const libraryBooks = makeBooks(count);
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
    const devBooks = withDevice ? makeDeviceBooks(10) : [];
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "library_list") return libraryBooks;
      if (command === "library_book_detail")
        return {
          contributors: [],
          language: "en",
          publisher: null,
          published: null,
          description: null,
          identifiers: [],
          words: null,
        };
      if (command === "cover_info") return null;
      if (command === "list_devices") return withDevice ? [device] : [];
      if (command === "device_books") return devBooks;
      if (command === "list_collections") return [];
      if (command === "books_on_device") return [];
      if (command === "goodreads_matches") return {};
      if (command === "setting_get") return null;
      return null;
    });
    const realStyle = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element) => {
      if (!element.classList.contains("grid")) return realStyle(element);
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
    await act(async () => root.render(<App />));
  };

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    setPlatformForTest("macos");
    localStorage.clear();
    readCache.clear();
    view = document.body.appendChild(document.createElement("div"));
    root = createRoot(view);
  });

  afterEach(async () => {
    await act(async () => root.unmount());
    view.remove();
    vi.restoreAllMocks();
  });

  const panel = (label = "Library") =>
    view.querySelector<HTMLElement>(
      `[role="tabpanel"][aria-label="${label}"]`,
    )!;
  const pressKey = (key: string, init: KeyboardEventInit = {}) =>
    act(async () => {
      (document.activeElement ?? document.body).dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          bubbles: true,
          cancelable: true,
          ...init,
        }),
      );
    });
  const button = (text: string, within: ParentNode = view) =>
    [...within.querySelectorAll("button")].find((b) =>
      b.textContent?.trim().startsWith(text),
    )!;

  it("uses one roving tab stop and 2D arrows in grid, shelves, and list views", async () => {
    await setup(12);
    const cards = () => [...panel().querySelectorAll<HTMLElement>(".card")];
    expect(cards().filter((c) => c.tabIndex === 0)).toHaveLength(1);
    expect(cards()[0].tabIndex).toBe(0);

    await act(async () => cards()[0].focus());
    await pressKey("ArrowRight");
    expect(document.activeElement).toBe(cards()[1]);
    expect(cards().filter((c) => c.tabIndex === 0)).toEqual([cards()[1]]);

    await pressKey("ArrowDown");
    expect(document.activeElement).toBe(cards()[5]);
    await pressKey("ArrowLeft");
    expect(document.activeElement).toBe(cards()[4]);
    await pressKey("ArrowUp");
    expect(document.activeElement).toBe(cards()[0]);
    await pressKey("End");
    expect(document.activeElement).toBe(cards()[11]);
    await pressKey("Home");
    expect(document.activeElement).toBe(cards()[0]);

    // Shift+ArrowRight extends selection, and Shift+ArrowLeft shrinks it back.
    await pressKey("ArrowRight", { shiftKey: true });
    expect(document.activeElement).toBe(cards()[1]);
    expect(view.textContent).toContain("2 selected");
    await pressKey("ArrowRight", { shiftKey: true });
    expect(document.activeElement).toBe(cards()[2]);
    expect(view.textContent).toContain("3 selected");
    await pressKey("ArrowLeft", { shiftKey: true });
    expect(document.activeElement).toBe(cards()[1]);
    expect(view.textContent).toContain("2 selected");

    // Escape clears selection and anchor; moving with plain arrows then Shift+Arrow
    // starts a fresh range from the newly focused book.
    await pressKey("Escape");
    expect(view.textContent).not.toContain("selected");
    await pressKey("ArrowRight");
    await pressKey("ArrowRight");
    expect(document.activeElement).toBe(cards()[3]);
    await pressKey("ArrowRight", { shiftKey: true });
    expect(document.activeElement).toBe(cards()[4]);
    expect(view.textContent).toContain("2 selected");

    // ⌘I jumps to details for a single selected book and Escape returns focus to the book.
    await act(async () => cards()[2].click());
    await pressKey("i", { metaKey: true });
    expect(
      view.querySelector(".panel-slot")?.contains(document.activeElement),
    ).toBe(true);
    await pressKey("Escape");
    expect(document.activeElement).toBe(cards()[2]);
    expect(await violations()).toEqual([]);

    // Series shelves move across shelves with arrows.
    await act(async () => button("Group by series").click());
    const shelfCards = () => [
      ...panel().querySelectorAll<HTMLElement>(".card"),
    ];
    expect(shelfCards().filter((c) => c.tabIndex === 0)).toHaveLength(1);
    await act(async () => shelfCards()[0].focus());
    await pressKey("End");
    expect(document.activeElement).toBe(shelfCards().at(-1));
    await pressKey("Home");
    expect(document.activeElement).toBe(shelfCards()[0]);
    expect(await violations()).toEqual([]);

    // List view moves vertically with Up/Down/Home/End and keeps one tab stop.
    await act(async () => button("Group by series").click());
    await act(async () => button("List").click());
    const rows = () => [
      ...panel().querySelectorAll<HTMLElement>(".list-row:not(.header)"),
    ];
    expect(rows().filter((r) => r.tabIndex === 0)).toHaveLength(1);
    await act(async () => rows()[0].focus());
    await pressKey("ArrowDown");
    expect(document.activeElement).toBe(rows()[1]);
    await pressKey("End");
    expect(document.activeElement).toBe(rows().at(-1));
    await pressKey("Home");
    expect(document.activeElement).toBe(rows()[0]);
    expect(await violations()).toEqual([]);
  });

  it("navigates in DeviceView grid and list views", async () => {
    await setup(4, true);
    await act(async () => button("On Kobo").click());
    const devCards = () => [
      ...panel("On Kobo").querySelectorAll<HTMLElement>(".card"),
    ];
    expect(devCards().filter((c) => c.tabIndex === 0)).toHaveLength(1);
    await act(async () => devCards()[0].focus());
    await pressKey("ArrowDown");
    expect(document.activeElement).toBe(devCards()[4]);
    await pressKey("End");
    expect(document.activeElement).toBe(devCards()[9]);

    await act(async () => button("List", panel("On Kobo")).click());
    const devRows = () => [
      ...panel("On Kobo").querySelectorAll<HTMLElement>(
        ".list-row:not(.header)",
      ),
    ];
    expect(devRows().filter((r) => r.tabIndex === 0)).toHaveLength(1);
    await act(async () => devRows()[0].focus());
    await pressKey("ArrowDown");
    expect(document.activeElement).toBe(devRows()[1]);
  });

  it("lands focus reliably on off-screen books in a >200-book windowed library", async () => {
    await setup(1000);
    const cards = () => [...panel().querySelectorAll<HTMLElement>(".card")];
    expect(cards().length).toBeLessThan(60);
    expect(cards().filter((c) => c.tabIndex === 0)).toHaveLength(1);

    await act(async () => cards()[0].focus());
    await pressKey("End");
    expect(document.activeElement?.getAttribute("aria-label")).toContain(
      "Book 1000",
    );
    expect(document.activeElement).not.toBe(document.body);
    expect((document.activeElement as HTMLElement).tabIndex).toBe(0);

    await pressKey("ArrowUp");
    expect(document.activeElement?.getAttribute("aria-label")).toContain(
      "Book 0996",
    );
    await pressKey("Home");
    expect(document.activeElement?.getAttribute("aria-label")).toContain(
      "Book 0001",
    );
  });
});
