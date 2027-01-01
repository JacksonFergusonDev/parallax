// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Finding, Proposal } from "../api/bindings";
import type { Book } from "../api/library";
import { readCache } from "../readCache";
import { LibraryCheck } from "./LibraryCheck";
import { bookId, bookIds } from "../dev/ids";

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {},
  invoke: vi.fn(),
  convertFileSrc: (path: string) => `asset:${path}`,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const book = (id: number, title: string, series: string | null = null) =>
  ({
    id,
    title,
    authors: [],
    tags: [],
    series,
    series_index: null,
    identifiers: [],
  }) as unknown as Book;

describe("LibraryCheck", () => {
  let root: Root;
  let host: HTMLDivElement;
  let findings: Finding[];
  let proposals: Proposal[];
  const onCovers = vi.fn();
  const onChanged = vi.fn();
  const calls = (command: string) =>
    vi
      .mocked(invoke)
      .mock.calls.filter(([c]) => c === command)
      .map(([, args]) => args);
  const click = (text: string) =>
    act(async () => {
      const target = [...host.querySelectorAll("button")].find((b) =>
        b.textContent?.includes(text),
      );
      if (!target) throw new Error(`no "${text}" in ${host.textContent}`);
      target.click();
    });
  const show = (...books: Book[]) =>
    act(async () => {
      root.render(
        <LibraryCheck
          books={new Map(books.map((b) => [b.id, b]))}
          mount={null}
          onShow={() => {}}
          onCovers={onCovers}
          onChanged={onChanged}
          onClose={() => {}}
        />,
      );
    });

  beforeEach(() => {
    (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
    readCache.clear();
    vi.clearAllMocks();
    findings = [];
    proposals = [];
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "library_check") return findings;
      if (command === "enhance_propose") return proposals;
      if (command === "library_repair") return (findings = []);
      return command === "enhance_apply" ? [] : null;
    });
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  it("repairs only the books that can be, then checks again", async () => {
    const repairs = { covers: 0, paths: 0, unlinked: 0, remaining: 0 };
    findings = [
      {
        check: "broken_links",
        book_ids: bookIds(1),
        detail: "a",
        repairs: { ...repairs, paths: 2 },
      },
      {
        check: "broken_links",
        book_ids: bookIds(2),
        detail: "b",
        repairs: { ...repairs, remaining: 1 },
      },
    ];
    await show(book(1, "One"), book(2, "Two"));
    expect(host.textContent).toContain("2 books could be better");
    expect(host.textContent).not.toContain("One");
    await click("Broken links");
    expect(host.textContent).toContain(
      "2 links or pictures will point to the right place.",
    );
    expect(host.textContent).toContain("can't be brought back");
    await click("Repair 1 book");
    expect(calls("library_repair")).toEqual([{ ids: [1] }]);
    expect(onChanged).toHaveBeenCalled();
    expect(calls("library_check")).toHaveLength(2);
    expect(host.textContent).toContain("Nothing to fix.");
  });

  it("hands books without a good cover over together", async () => {
    findings = [
      { check: "no_cover", book_ids: bookIds(1), detail: "" },
      { check: "small_cover", book_ids: bookIds(2), detail: "500×750" },
    ];
    await show(book(1, "One"), book(2, "Two"));
    await click("Covers to improve");
    await click("Find better covers");
    expect(onCovers).toHaveBeenCalledWith(findings);
  });

  it("asks once for a series' author, and fills in only what's sure", async () => {
    findings = [1, 2, 3].map((id) => ({
      check: "no_author" as const,
      book_ids: bookIds(id),
      detail: "",
    }));
    const found = (
      book_id: number,
      name: string,
      confident: boolean,
    ): Proposal => ({
      book_id: bookId(book_id),
      series: null,
      genres: [],
      problems: [],
      authors: { names: [name], sources: ["File name"], confident },
    });
    proposals = [found(1, "Ann Author", true), found(3, "Bo Guess", false)];
    await show(
      book(1, "Saga 1", "Saga"),
      book(2, "Saga 2", "Saga"),
      book(3, "Alone"),
    );
    await click("No author");
    expect(host.querySelectorAll(".author-fixes input")).toHaveLength(2);
    await click("Find authors");
    const values = [
      ...host.querySelectorAll<HTMLInputElement>(".author-fixes input"),
    ].map((i) => i.value);
    expect(values).toEqual(["Ann Author", ""]);
    await click("Save authors of 2 books");
    expect(calls("enhance_apply")).toEqual([
      {
        accepted: [1, 2].map((book_id) => ({
          book_id,
          authors: ["Ann Author"],
          author_sources: ["File name"],
          series: null,
          genres: [],
        })),
      },
    ]);
  });

  it("batches found authors into one apply call and falls back to detail for zero repair counts", async () => {
    findings = [
      {
        check: "broken_links",
        book_ids: bookIds(1),
        detail: "missing.xhtml",
        repairs: { covers: 0, paths: 0, unlinked: 0, remaining: 0 },
      },
      { check: "no_author", book_ids: bookIds(1), detail: "" },
      { check: "no_author", book_ids: bookIds(2), detail: "" },
    ];
    proposals = [
      {
        book_id: bookId(1),
        series: null,
        genres: [],
        problems: [],
        authors: {
          names: ["Ann Author"],
          sources: ["Open Library"],
          confident: true,
        },
      },
      {
        book_id: bookId(2),
        series: null,
        genres: [],
        problems: [],
        authors: {
          names: ["Bo Writer"],
          sources: ["Open Library"],
          confident: true,
        },
      },
    ];
    await show(book(1, "One"), book(2, "Two"));
    await click("Broken links");
    expect(host.textContent).toContain("missing.xhtml");
    expect(host.textContent).not.toContain("One.");
    await click("No author");
    await click("Find authors");
    await click("Save authors of 2 books");
    expect(calls("enhance_apply")).toHaveLength(1);
    expect(calls("enhance_apply")[0]).toEqual({
      accepted: [
        {
          book_id: 1,
          authors: ["Ann Author"],
          author_sources: ["Open Library"],
          series: null,
          genres: [],
        },
        {
          book_id: 2,
          authors: ["Bo Writer"],
          author_sources: ["Open Library"],
          series: null,
          genres: [],
        },
      ],
    });
  });
});
