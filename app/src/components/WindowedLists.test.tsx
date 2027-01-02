// @vitest-environment jsdom
// Windowing tests for GoodreadsTable, DuplicateReview and LibraryCheck:
// rendered DOM rows stay bounded at 1,000+ items while preserving totals and
// accessibility.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { BookId, Finding } from "../api/bindings";
import type { Book } from "../api/library";
import type { InsightBook } from "../goodreadsInsights";
import { GoodreadsTable } from "./GoodreadsTable";
import { DuplicateReview, type ReviewGroup } from "./DuplicateReview";
import { LibraryCheck } from "./LibraryCheck";
import { readCache } from "../readCache";
import { violations } from "../a11y/axe";
import { bookId, bookIds } from "../dev/ids";

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {},
  invoke: vi.fn(),
  convertFileSrc: (path: string) => `asset:${path}`,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

describe("windowed lists at 1,000+ items", () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    readCache.clear();
    vi.clearAllMocks();
    const realStyle = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element) => {
      if (element.classList.contains("duplicate-cards")) {
        return {
          display: "grid",
          gridTemplateColumns: "170px 170px 170px",
          rowGap: "16px",
          paddingTop: "4px",
          marginTop: "0px",
          marginBottom: "0px",
        } as CSSStyleDeclaration;
      }
      return realStyle(element);
    });
    vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(
      function (this: Element) {
        return this.matches(
          ".scroll, .duplicate-cards, .check-body, .check-books, .author-fixes",
        )
          ? 600
          : 0;
      },
    );
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const scroller = this.closest(
          ".scroll, .duplicate-cards, .check-body, .check-books, .author-fixes",
        );
        const top = !scroller || scroller === this ? 0 : -scroller.scrollTop;
        const height = this.matches(".duplicate-cards [data-window-item]")
          ? 240
          : this.matches("[data-window-item]")
            ? 44
            : this.matches("[data-window-header]")
              ? 48
              : 0;
        return { top, height } as DOMRect;
      },
    );
    host = document.body.appendChild(document.createElement("div"));
    root = createRoot(host);
  });

  afterEach(async () => {
    await act(async () => root.unmount());
    host.remove();
    vi.restoreAllMocks();
  });

  it("windows GoodreadsTable when showing all 1,200 books", async () => {
    const books: InsightBook[] = Array.from({ length: 1200 }, (_, i) => ({
      goodreads_id: String(i + 1),
      title: `Goodreads Book ${i + 1}`,
      series: null,
      authors: [`Author ${i % 20}`],
      isbn: null,
      isbn13: null,
      publisher: null,
      binding: null,
      pages: 300,
      year_published: 2020,
      original_year: 2020,
      rating: 4,
      shelf: "read",
      shelves: [],
      date_read: "2025-01-01",
      date_added: "2024-01-01",
      read_count: 1,
      review: null,
      library: [],
    }));
    await act(async () => {
      root.render(
        <div className="scroll">
          <GoodreadsTable
            books={books}
            filter={{ status: "all", inLibrary: false }}
            onFilter={() => {}}
          />
        </div>,
      );
    });
    expect(host.querySelectorAll("tbody tr[data-window-item]")).toHaveLength(
      25,
    );
    await act(async () => {
      host.querySelector<HTMLButtonElement>(".gr-more")!.click();
    });
    const rendered = host.querySelectorAll("tbody tr[data-window-item]");
    expect(rendered.length).toBeGreaterThan(0);
    expect(rendered.length).toBeLessThan(120);
    expect(host.querySelector("table")?.getAttribute("aria-label")).toContain(
      "1,200",
    );
    expect(host.querySelector("table")?.getAttribute("aria-rowcount")).toBe(
      "1201",
    );
    expect(rendered[0].getAttribute("aria-rowindex")).toBe("2");
    expect(await violations(host)).toEqual([]);
  });

  it("windows DuplicateReview when a group has 1,000 members", async () => {
    const group: ReviewGroup<BookId> = {
      key: "huge",
      reasons: ["same_title_and_author"],
      members: Array.from({ length: 1000 }, (_, i) => ({
        id: bookId(i + 1),
        title: `Duplicate ${i + 1}`,
        subtitle: "Author",
        cover: null,
        facts: ["EPUB · 1 MB"],
        remove: i > 0,
      })),
    };
    await act(async () => {
      root.render(
        <DuplicateReview
          place="library"
          groups={Promise.resolve([group])}
          prepareRemove={async () => null}
          dismiss={async () => {}}
          onChanged={() => {}}
          onClose={() => {}}
        />,
      );
    });
    const rendered = host.querySelectorAll(
      ".duplicate-cards > li[data-window-item]",
    );
    expect(rendered.length).toBeGreaterThan(0);
    expect(rendered.length).toBeLessThan(120);
    expect(
      host.querySelector(".duplicate-cards")?.getAttribute("aria-label"),
    ).toContain("1,000");
    expect(rendered[0].getAttribute("aria-setsize")).toBe("1000");
    expect(rendered[0].getAttribute("aria-posinset")).toBe("1");
    expect(await violations(host)).toEqual([]);
  });

  it("windows LibraryCheck fix lists, author fixes, and other findings at 1,000+ items", async () => {
    const count = 1100;
    const books = new Map<BookId, Book>(
      Array.from({ length: count }, (_, i) => [
        bookId(i + 1),
        {
          id: bookId(i + 1),
          title: `Book ${i + 1}`,
          authors: [],
          tags: [],
          series: null,
          series_index: null,
        } as unknown as Book,
      ]),
    );
    const findings: Finding[] = [
      ...Array.from({ length: count }, (_, i) => ({
        check: "no_cover" as const,
        book_ids: bookIds(i + 1),
        detail: "",
      })),
      ...Array.from({ length: count }, (_, i) => ({
        check: "no_author" as const,
        book_ids: bookIds(i + 1),
        detail: "",
      })),
      ...Array.from({ length: count }, (_, i) => ({
        check: "missing_files" as const,
        book_ids: bookIds(i + 1),
        detail: "Missing file",
      })),
    ];
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "library_check") return findings;
      return null;
    });
    await act(async () => {
      root.render(
        <LibraryCheck
          books={books}
          mount={null}
          onShow={() => {}}
          onCovers={() => {}}
          onChanged={() => {}}
          onClose={() => {}}
        />,
      );
    });
    // Other findings list is windowed.
    const otherItems = host.querySelectorAll(
      ".check-groups li[data-window-item]",
    );
    expect(otherItems.length).toBeGreaterThan(0);
    expect(otherItems.length).toBeLessThan(120);

    // Covers to improve fix panel is windowed in its own scroll container
    // without disturbing .check-body's CheckGroupList windowing.
    const checkBody = host.querySelector<HTMLElement>(".check-body")!;
    expect(checkBody.style.overflowAnchor).toBe("none");
    const coversCard = [
      ...host.querySelectorAll<HTMLButtonElement>(".tool-card"),
    ].find((b) => b.textContent?.includes("Covers to improve"))!;
    await act(async () => coversCard.click());
    const coverList = host.querySelector<HTMLElement>(".check-books")!;
    const coverItems = coverList.querySelectorAll("li[data-window-item]");
    expect(coverItems.length).toBeGreaterThan(0);
    expect(coverItems.length).toBeLessThan(120);
    expect(coverItems[0].getAttribute("aria-setsize")).toBe(String(count));
    expect(coverList.style.overflowAnchor).toBe("none");
    expect(checkBody.style.overflowAnchor).toBe("none");

    // Closing the fix panel keeps CheckGroupList's overflowAnchor intact.
    await act(async () => coversCard.click());
    expect(checkBody.style.overflowAnchor).toBe("none");

    // No author fix panel is windowed.
    const authorCard = [
      ...host.querySelectorAll<HTMLButtonElement>(".tool-card"),
    ].find((b) => b.textContent?.includes("No author"))!;
    await act(async () => authorCard.click());
    const authorItems = host.querySelectorAll(
      ".author-fixes li[data-window-item]",
    );
    expect(authorItems.length).toBeGreaterThan(0);
    expect(authorItems.length).toBeLessThan(120);
    expect(authorItems[0].getAttribute("aria-setsize")).toBe(String(count));
    expect(await violations(host)).toEqual([]);
  });
});
