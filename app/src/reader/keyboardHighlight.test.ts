// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import readerPage from "../../reader.html?raw";
import { violations } from "../a11y/axe";
import type { HighlightColor } from "./backend";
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

  it("segments words cleanly", () => {
    const doc = sampleBookDoc();
    const words = collectUnits(doc, "word");
    expect(words.slice(0, 5).map((u) => u.text)).toEqual([
      "Chapter",
      "One",
      "First",
      "sentence",
      "here",
    ]);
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

  it("switches to word granularity, offers Define, and cancels cleanly on Escape", () => {
    const bookDoc = sampleBookDoc();
    const onDefine = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);

    const kb = setUpKeyboardHighlight({
      getPage: () => ({ doc: bookDoc, index: 0 }),
      onSave: async () => {},
      onSaveWithNote: async () => {},
      onDefine,
      announce: vi.fn(),
      onExitFocus: vi.fn(),
    });

    kb.start(opener);
    // Switch to word mode with 's'.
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

    // Press Escape to cancel and restore focus to opener.
    kb.handleKey(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(kb.isOpen()).toBe(false);
    expect(document.activeElement).toBe(opener);
  });
});
