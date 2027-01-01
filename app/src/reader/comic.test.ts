// @vitest-environment jsdom
import { beforeAll, describe, expect, it, vi } from "vitest";
import readerPage from "../../reader.html?raw";
import type { OpenedBook } from "./backend";
import type { ComicBook } from "../api/bindings";
import { readComic } from "./comic";

vi.mock("./backend", () => ({
  comicPage: async () => new ArrayBuffer(1),
  deleteHighlight: async () => {},
  highlights: async () => [],
  onMenuCommand: () => {},
  onSettingsPush: () => {},
  saveHighlight: async (h: object) => ({ id: 1, ...h }),
  saveLatestPosition: () => () => {},
  saveSettings: async () => {},
}));

const element = <T extends HTMLElement = HTMLElement>(id: string) =>
  document.getElementById(id) as T;
const where = () => element("progress").textContent;

function press(key: string) {
  const target = document.activeElement ?? document.body;
  target.dispatchEvent(
    new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
  );
}

/** What a mouse does in a browser that focuses the button it clicks. */
function mouseClick(button: HTMLElement) {
  button.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  button.focus();
  button.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
}

/** Tab to a button and press it. */
function keyboardClick(button: HTMLElement) {
  press("Tab");
  button.focus();
  button.click();
}

const panelButtons = () => element("toc").querySelectorAll("button");

beforeAll(async () => {
  const page = new DOMParser().parseFromString(readerPage, "text/html");
  page.querySelectorAll("script").forEach((script) => script.remove());
  document.body.innerHTML = page.body.innerHTML;
  window.matchMedia = () =>
    ({ matches: false, addEventListener() {} }) as unknown as MediaQueryList;
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  HTMLImageElement.prototype.decode = async () => {};
  URL.createObjectURL = () => "blob:page";
  URL.revokeObjectURL = () => {};
  Element.prototype.scrollTo = () => {};
  Element.prototype.scrollBy = () => {};
  const pages = Array.from({ length: 8 }, () => ({ width: 60, height: 80 }));
  await readComic(
    {
      title: "Comic",
      position: null,
      appTheme: "light",
      settings: { theme: "auto", spread: "single" },
    } as unknown as OpenedBook,
    {
      direction: "ltr",
      cover: 0,
      pages,
      chapters: [
        { title: "One", page: 0 },
        { title: "Three", page: 2 },
      ],
    } as unknown as ComicBook,
  );
});

describe("the comic reader's keyboard", () => {
  it("turns the page on Space after a mouse click on a button", () => {
    mouseClick(element("next"));
    expect(where()).toBe("Page 2 of 8");
    press(" ");
    expect(where()).toBe("Page 3 of 8");
    mouseClick(element("prev"));
    press(" ");
    expect(where()).toBe("Page 3 of 8");
    mouseClick(element("appearance"));
    expect(element("settings").contains(document.activeElement)).toBe(false);
    press(" ");
    expect(where()).toBe("Page 4 of 8");
    mouseClick(element("appearance"));
  });

  it("leaves Space to a button reached by keyboard", () => {
    press("Tab");
    element("next").focus();
    const before = where();
    press(" ");
    expect(where()).toBe(before);
  });

  it("goes to the page after choosing a chapter", () => {
    keyboardClick(element("contents"));
    keyboardClick(panelButtons()[1]);
    expect(element("toc").hidden).toBe(true);
    expect(document.activeElement).toBe(element("book"));
    press(" ");
    expect(where()).toBe("Page 4 of 8");
    expect(element("toc").hidden).toBe(true);
  });

  it("turns the page with one Down press at 100% zoom", () => {
    const viewer = element("book");
    Object.defineProperty(viewer, "scrollHeight", {
      value: 900,
      configurable: true,
    });
    Object.defineProperty(viewer, "clientHeight", {
      value: 300,
      configurable: true,
    });
    press("ArrowDown");
    expect(where()).toBe("Page 5 of 8");
  });

  it("scrolls an enlarged page before turning it", () => {
    element("comic-plus").click();
    const before = where();
    press("ArrowDown");
    expect(where()).toBe(before);
    element("comic-reset").click();
  });
});
