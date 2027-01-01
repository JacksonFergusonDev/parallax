// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import readerPage from "../../reader.html?raw";
import { violations } from "../a11y/axe";
import type { HighlightColor } from "../api/bindings";
import {
  collectUnits,
  rangeForSelection,
  setUpKeyboardHighlight,
} from "./keyboardHighlight";

const element = (id: string) => document.getElementById(id) as HTMLElement;

beforeEach(() => {
  const page = new DOMParser().parseFromString(readerPage, "text/html");
  page.querySelectorAll("script").forEach((s) => s.remove());
  document.body.innerHTML = page.body.innerHTML;
  document.title = page.title;
  element("title").textContent = "Dune";
});

function sampleBookDoc(): Document {
  const doc = document.implementation.createHTMLDocument("Chapter");
  doc.body.innerHTML = `
    <h1>Chapter One</h1>
    <p>First sentence here. Second <em>emphasised</em> sentence here.</p>
    <p>Final paragraph.</p>
  `;
  return doc;
}

describe("collectUnits and rangeForSelection", () => {
  it("segments sentences cleanly across paragraphs and inline markup", () => {
    const doc = sampleBookDoc();
    const sentences = collectUnits(doc, "sentence");
    expect(sentences.map((u) => u.text)).toEqual([
      "Chapter One",
      "First sentence here.",
      "Second emphasised sentence here.",
      "Final paragraph.",
    ]);

    // Forward range spanning two sentences.
    const fwd = rangeForSelection(doc, sentences, 1, 2)!;
    expect(fwd.toString().replace(/\s+/g, " ").trim()).toBe(
      "First sentence here. Second emphasised sentence here.",
    );

    // Backward range (anchor > focus) covers the exact same text.
    const bwd = rangeForSelection(doc, sentences, 2, 1)!;
    expect(bwd.toString().replace(/\s+/g, " ").trim()).toBe(
      "First sentence here. Second emphasised sentence here.",
    );
  });

  it("segments words cleanly and respects <br> boundaries", () => {
    const doc = sampleBookDoc();
    const words = collectUnits(doc, "word");
    expect(words.slice(0, 5).map((u) => u.text)).toEqual([
      "Chapter",
      "One",
      "First",
      "sentence",
      "here",
    ]);

    const brDoc = document.implementation.createHTMLDocument("Poem");
    brDoc.body.innerHTML = "<p>Line one<br/>Line two</p>";
    expect(collectUnits(brDoc, "sentence").map((u) => u.text)).toEqual([
      "Line one",
      "Line two",
    ]);
  });

  it("filters units against the visible reader viewport across paginated pages", () => {
    const doc = document.implementation.createHTMLDocument("Paginated");
    doc.body.innerHTML =
      "<p>Page one sentence. Page two sentence. Page three sentence.</p>";
    const origCreateRange = doc.createRange.bind(doc);
    vi.spyOn(doc, "createRange").mockImplementation(() => {
      const range = origCreateRange();
      range.getClientRects = () => {
        const text = range.toString();
        // Simulate a 3-column chapter iframe scrolled to page 2 (offset left = -800).
        // Page 1 is at x = -760..-100, Page 2 is at x = 40..700, Page 3 is at x = 840..1500.
        let left = 40;
        if (text.includes("Page one")) left = -760;
        else if (text.includes("Page three")) left = 840;
        const rect = {
          left,
          top: 40,
          right: left + 300,
          bottom: 70,
          width: 300,
          height: 30,
          x: left,
          y: 40,
          toJSON: () => ({}),
        } as DOMRect;
        return [rect] as unknown as DOMRectList;
      };
      return range;
    });

    const visible = collectUnits(doc, "sentence", {
      left: 0,
      top: 0,
      right: 800,
      bottom: 600,
      width: 800,
      height: 600,
    });
    expect(visible.map((u) => u.text)).toEqual(["Page two sentence."]);
  });
});

describe("setUpKeyboardHighlight", () => {
  it("moves, extends, picks colour, saves via the same pipeline, and passes axe", async () => {
    const bookDoc = sampleBookDoc();
    const onSave = vi.fn<
      (range: Range, section: number, color: HighlightColor) => Promise<void>
    >(async () => {});
    const onSaveWithNote = vi.fn<
      (range: Range, section: number, color: HighlightColor) => Promise<void>
    >(async () => {});
    const onDefine = vi.fn();
    const announce = vi.fn();
    const onExitFocus = vi.fn();

    const kb = setUpKeyboardHighlight({
      getPage: () => ({ doc: bookDoc, index: 2 }),
      onSave,
      onSaveWithNote,
      onDefine,
      announce,
      onExitFocus,
    });

    expect(kb.start()).toBe(true);
    expect(kb.isOpen()).toBe(true);
    expect(element("kb-highlight-preview").textContent).toBe("Chapter One");
    expect(await violations(element("kb-highlight"))).toEqual([]);

    // ArrowRight moves to first body sentence.
    expect(
      kb.handleKey(new KeyboardEvent("keydown", { key: "ArrowRight" })),
    ).toBe(true);
    expect(element("kb-highlight-preview").textContent).toBe(
      "First sentence here.",
    );

    // Space and PageDown are swallowed while highlight mode is active.
    expect(kb.handleKey(new KeyboardEvent("keydown", { key: " " }))).toBe(true);
    expect(
      kb.handleKey(new KeyboardEvent("keydown", { key: "PageDown" })),
    ).toBe(true);

    // Shift+ArrowRight extends to include the second sentence.
    expect(
      kb.handleKey(
        new KeyboardEvent("keydown", { key: "ArrowRight", shiftKey: true }),
      ),
    ).toBe(true);
    expect(element("kb-highlight-preview").textContent).toBe(
      "First sentence here. Second emphasised sentence here.",
    );

    // Press '2' for green highlight.
    expect(kb.handleKey(new KeyboardEvent("keydown", { key: "2" }))).toBe(true);
    expect(
      document
        .querySelector('[data-kb-color="green"]')
        ?.getAttribute("aria-pressed"),
    ).toBe("true");

    // Press Enter to confirm and save.
    expect(kb.handleKey(new KeyboardEvent("keydown", { key: "Enter" }))).toBe(
      true,
    );
    await vi.waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
    const [savedRange, savedSection, savedColor] = onSave.mock.calls[0];
    expect(savedRange.toString().replace(/\s+/g, " ").trim()).toBe(
      "First sentence here. Second emphasised sentence here.",
    );
    expect(savedSection).toBe(2);
    expect(savedColor).toBe("green");
    expect(kb.isOpen()).toBe(false);
    expect(onExitFocus).toHaveBeenCalled();
  });

  it("toggles sentence <-> word keeping the enclosing sentence, offers Define, and restores focus cleanly", () => {
    const bookDoc = sampleBookDoc();
    const onDefine = vi.fn();
    const onExitFocus = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);

    const kb = setUpKeyboardHighlight({
      getPage: () => ({ doc: bookDoc, index: 0 }),
      onSave: async () => {},
      onSaveWithNote: async () => {},
      onDefine,
      announce: vi.fn(),
      onExitFocus,
    });

    kb.start(opener);
    // Switch to word mode ('Chapter'), step into middle of 'First sentence here.' ('sentence').
    kb.handleKey(new KeyboardEvent("keydown", { key: "s" }));
    expect(element("kb-highlight-unit").textContent).toBe("Word");
    expect(element("kb-highlight-preview").textContent).toBe("Chapter");
    expect(element("kb-highlight-define").hidden).toBe(false);

    // Press 'd' to define the selected word.
    kb.handleKey(new KeyboardEvent("keydown", { key: "d" }));
    expect(onDefine).toHaveBeenCalledWith(
      "Chapter",
      expect.any(Object),
      element("kb-highlight-define"),
    );

    // Move to 'sentence' (mid-sentence) and switch back to sentence mode:
    // must select the enclosing sentence ('First sentence here.'), not jump ahead.
    kb.handleKey(new KeyboardEvent("keydown", { key: "ArrowRight" })); // One
    kb.handleKey(new KeyboardEvent("keydown", { key: "ArrowRight" })); // First
    kb.handleKey(new KeyboardEvent("keydown", { key: "ArrowRight" })); // sentence
    expect(element("kb-highlight-preview").textContent).toBe("sentence");
    kb.handleKey(new KeyboardEvent("keydown", { key: "s" }));
    expect(element("kb-highlight-unit").textContent).toBe("Sentence");
    expect(element("kb-highlight-preview").textContent).toBe(
      "First sentence here.",
    );

    // If opener is hidden, Escape falls back to onExitFocus instead of focusing a hidden button.
    opener.hidden = true;
    kb.handleKey(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(kb.isOpen()).toBe(false);
    expect(onExitFocus).toHaveBeenCalled();
  });

  it("reports save failures cleanly without unhandled rejections", async () => {
    const bookDoc = sampleBookDoc();
    const onError = vi.fn();
    const announce = vi.fn();
    const onExitFocus = vi.fn();

    const kb = setUpKeyboardHighlight({
      getPage: () => ({ doc: bookDoc, index: 0 }),
      onSave: async () => {
        throw new Error("disk full");
      },
      onSaveWithNote: async () => {},
      onDefine: vi.fn(),
      announce,
      onExitFocus,
      onError,
    });

    kb.start();
    kb.handleKey(new KeyboardEvent("keydown", { key: "Enter" }));
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1));
    expect(announce).toHaveBeenCalledWith("That highlight could not be saved.");
    expect(onExitFocus).toHaveBeenCalled();
  });
});
