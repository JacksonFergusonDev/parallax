// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import readerPage from "../../reader.html?raw";
import { violations } from "../a11y/axe";
import type { DictionaryLookup } from "../api/bindings";
import { isDefinableSelection, setUpDictionary } from "./dictionary";

const element = (id: string) => document.getElementById(id) as HTMLElement;

beforeEach(() => {
  const page = new DOMParser().parseFromString(readerPage, "text/html");
  page.querySelectorAll("script").forEach((s) => s.remove());
  document.body.innerHTML = page.body.innerHTML;
  document.title = page.title;
  element("title").textContent = "Dune";
});

describe("isDefinableSelection", () => {
  it("accepts single words and short 1 to 3 word phrases", () => {
    expect(isDefinableSelection("riverbank")).toBe(true);
    expect(isDefinableSelection("“well-known,”")).toBe(true);
    expect(isDefinableSelection("ice cream")).toBe(true);
    expect(isDefinableSelection("out of hand")).toBe(true);
  });

  it("rejects empty text, numbers only, and long passages", () => {
    expect(isDefinableSelection("")).toBe(false);
    expect(isDefinableSelection("   ")).toBe(false);
    expect(isDefinableSelection("12345")).toBe(false);
    expect(isDefinableSelection("one two three four")).toBe(false);
    expect(isDefinableSelection("a".repeat(60))).toBe(false);
  });
});

describe("setUpDictionary", () => {
  const sampleResult: DictionaryLookup = {
    query: "jumped",
    matched: "jumped",
    entries: [
      {
        lemma: "jump",
        displayLemma: "jump",
        groups: [
          {
            partOfSpeech: "verb",
            senses: [
              {
                definition: "move forward by leaps and bounds",
                examples: ["The fox jumped over the log."],
                synonyms: ["leap", "bound"],
              },
              {
                definition: "move suddenly as if in surprise",
                examples: [],
                synonyms: ["start"],
              },
              {
                definition: "increase suddenly",
                examples: [],
                synonyms: [],
              },
              {
                definition: "pass abruptly from one state to another",
                examples: [],
                synonyms: [],
              },
            ],
          },
        ],
      },
    ],
  };

  it("renders definitions, examples, synonyms, and expands extra senses", async () => {
    const lookup = vi.fn(async (q: string): Promise<DictionaryLookup | null> =>
      q === "leap"
        ? {
            query: "leap",
            matched: "leap",
            entries: [
              {
                lemma: "leap",
                displayLemma: "leap",
                groups: [
                  {
                    partOfSpeech: "verb",
                    senses: [
                      {
                        definition: "spring into the air",
                        examples: [],
                        synonyms: [],
                      },
                    ],
                  },
                ],
              },
            ],
          }
        : sampleResult,
    );
    const announce = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);

    const dict = setUpDictionary({ lookup, announce });
    dict.open(
      "jumped",
      { left: 100, right: 160, top: 100, bottom: 120 },
      opener,
    );

    await vi.waitFor(() => {
      expect(element("dictionary-word").textContent).toBe("jump");
    });
    expect(element("dictionary-meta").textContent).toBe('From "jumped"');
    // No duplicate "From" label inside dictionary body.
    expect(document.querySelector(".dictionary-lemma-note")).toBeNull();
    expect(document.querySelectorAll(".dictionary-senses li")).toHaveLength(3);
    expect(
      document.querySelector(".dictionary-example")?.textContent,
    ).toContain("The fox jumped over the log.");

    // Expand remaining sense.
    const more = document.querySelector<HTMLButtonElement>(".dictionary-more")!;
    expect(more.textContent).toBe("Show 1 more sense");
    more.click();
    expect(document.querySelectorAll(".dictionary-senses li")).toHaveLength(4);

    // Follow a synonym and navigate back; focus stays inside #dictionary.
    const syn = document.querySelector<HTMLButtonElement>(
      ".dictionary-synonym",
    )!;
    expect(syn.textContent).toBe("leap");
    syn.focus();
    syn.click();
    await vi.waitFor(() => {
      expect(element("dictionary-word").textContent).toBe("leap");
    });
    expect(element("dictionary-back").hidden).toBe(false);
    expect(element("dictionary").contains(document.activeElement)).toBe(true);

    element("dictionary-back").focus();
    element("dictionary-back").click();
    await vi.waitFor(() => {
      expect(element("dictionary-word").textContent).toBe("jump");
    });
    expect(element("dictionary-back").hidden).toBe(true);
    expect(element("dictionary").contains(document.activeElement)).toBe(true);

    // ArrowDown scrolls the body; Escape closes and restores focus to opener.
    expect(
      dict.handleKey(new KeyboardEvent("keydown", { key: "ArrowDown" })),
    ).toBe(true);
    expect(
      dict.handleKey(new KeyboardEvent("keydown", { key: "ArrowRight" })),
    ).toBe(true);
    element("dictionary-close").focus();
    dict.close();
    expect(dict.isOpen()).toBe(false);
    expect(document.activeElement).toBe(opener);
  });

  it("falls back cleanly when opener is hidden on close", async () => {
    const onFallbackFocus = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);
    const dict = setUpDictionary({
      lookup: async () => null,
      onFallbackFocus,
    });
    dict.open("quuxblarg", null, opener);
    await vi.waitFor(() => {
      expect(element("dictionary-body").textContent).toContain(
        'No definition found for "quuxblarg".',
      );
    });
    expect(await violations(element("dictionary"))).toEqual([]);
    opener.hidden = true;
    element("dictionary-close").focus();
    dict.close();
    expect(onFallbackFocus).toHaveBeenCalledTimes(1);
  });
});
