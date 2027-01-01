// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { HighlightsView, PAGE } from "./HighlightsView";
import { mockHighlights } from "../dev/highlightsMock";
import { readCache } from "../readCache";
import type { Highlight } from "../api/bindings";
import type { Book } from "../api/library";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const library = [3, 4, 5, 7].map(
  (id) => ({ id, title: `Book ${id}`, authors: ["Someone"] }) as Book,
);

describe("HighlightsView", () => {
  let root: Root;
  let host: HTMLDivElement;
  let items: Highlight[];
  const calls = (command: string) =>
    vi.mocked(invoke).mock.calls.filter(([c]) => c === command);
  const show = async (active = true) => {
    await act(async () => {
      root.render(<HighlightsView active={active} library={library} />);
    });
  };
  const button = (text: string) =>
    [...host.querySelectorAll("button")].find((b) => b.textContent === text)!;
  const click = (element: Element) =>
    act(async () => {
      (element as HTMLElement).click();
    });
  const type = (value: string) =>
    act(async () => {
      const input = host.querySelector<HTMLInputElement>(
        'input[type="search"]',
      )!;
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )!.set!.call(input, value);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  const shown = () => host.querySelectorAll("li.highlight").length;

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    host = document.body.appendChild(document.createElement("div"));
    root = createRoot(host);
    items = mockHighlights("");
    readCache.clear();
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "highlights_list"
        ? items
        : command === "highlights_export"
          ? { highlights: 1, books: 1, folder: null }
          : undefined,
    );
    localStorage.clear();
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  it("reads nothing until it's on screen, then again each time", async () => {
    await show(false);
    expect(calls("highlights_list")).toHaveLength(0);
    await show(true);
    expect(shown()).toBe(6);
    await show(false);
    expect(shown()).toBe(6);
    items = items.slice(0, 2);
    await show(true);
    expect(calls("highlights_list")).toHaveLength(2);
    expect(shown()).toBe(2);
  });

  it("says how to get highlights when there are none", async () => {
    items = [];
    await show();
    expect(host.textContent).toContain("No highlights yet");
  });

  it("searches, and offers a way back when nothing matches", async () => {
    await show();
    await type("funny");
    expect(shown()).toBe(1);
    await type("zzz");
    expect(host.textContent).toContain("No highlights match");
    await click(button("Clear search and filters"));
    expect(shown()).toBe(6);
  });

  it("opens at the passage, or only the book when it can't be found", async () => {
    await show();
    await click(button("Open passage"));
    expect(calls("reader_open")[0][1]).toMatchObject({
      id: 4,
      place: { href: "c1.xhtml" },
    });
    await click(button("Open book"));
    expect(calls("reader_open")[1][1]).toEqual({
      id: 7,
      place: undefined,
    });
  });

  it("drops an error once you move on", async () => {
    await show();
    vi.mocked(invoke).mockRejectedValueOnce("that book is gone");
    await click(button("Open passage"));
    expect(host.textContent).toContain("that book is gone");
    await click(button("Open passage"));
    expect(host.textContent).not.toContain("that book is gone");
    vi.mocked(invoke).mockRejectedValueOnce("that book is gone");
    await click(button("Open passage"));
    await type("funny");
    expect(host.textContent).not.toContain("that book is gone");
  });

  it("says a first read failed, not that there are none", async () => {
    vi.mocked(invoke).mockRejectedValueOnce("database is locked");
    await show();
    expect(host.textContent).toContain("database is locked");
    expect(host.textContent).not.toContain("No highlights yet");
    await click(button("Try again"));
    expect(shown()).toBe(6);
  });

  it("draws a few thousand a page at a time", async () => {
    items = mockHighlights("?highlights=many");
    await show();
    expect(shown()).toBe(PAGE);
    await click(button("Show more"));
    expect(shown()).toBe(PAGE * 2);
  });

  it("exports what's shown, or everything", async () => {
    vi.mocked(open).mockResolvedValue("/tmp/vault");
    await show();
    await type("funny");
    await click(button("Export…"));
    expect(host.textContent).toContain(
      "The book you're showing, with all its highlights",
    );
    await click(button("Choose folder…"));
    expect(calls("highlights_export")[0][1]).toEqual({
      format: "folder",
      path: "/tmp/vault",
      keys: ["mock:4"],
    });
    const everything = [
      ...host.querySelectorAll<HTMLInputElement>('input[name="scope"]'),
    ][1];
    await click(everything);
    await click(button("Choose folder…"));
    expect(calls("highlights_export")[1][1]).toMatchObject({ keys: null });
  });
});
