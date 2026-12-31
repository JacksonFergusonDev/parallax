// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import {
  comicPlace,
  findQuote,
  onPlace,
  placeHold,
  placeTarget,
} from "./place";

const page = (body: string) =>
  new DOMParser().parseFromString(`<body>${body}</body>`, "text/html");

describe("findQuote", () => {
  const found = (body: string, quote: string) =>
    findQuote(page(body), quote)?.toString();

  it("finds text across elements, spacing, case and accents", () => {
    expect(
      found(
        "<p>The <em>Qu\u0301ick</em>\n  brown fox</p>",
        "the quick BROWN fox",
      ),
    ).toBe("The Qu\u0301ick\n  brown fox");
    expect(found("<p>A caf\u00e9 by the sea</p>", "cafe by")).toBe(
      "caf\u00e9 by",
    );
    expect(found("<h1>One</h1><p>two</p>", "One two")).toBe("Onetwo");
  });

  it("ignores soft hyphens and script text", () => {
    expect(found("<p>extra\u00adordinary</p>", "extraordinary")).toBe(
      "extra\u00adordinary",
    );
    expect(
      found("<script>secret words</script><p>plain</p>", "secret words"),
    ).toBeUndefined();
  });

  it("handles text without spaces and characters outside the BMP", () => {
    expect(found("<p>我们在海边看日出</p>", "海边看")).toBe("海边看");
    expect(found("<p>a \u{1F600} smile</p>", "\u{1F600} smile")).toBe(
      "\u{1F600} smile",
    );
  });

  it("only matches whole words", () => {
    const body = "<p>We breathe sea.</p><p>The <em>sea</em>.</p>";
    expect(findQuote(page(body), "The sea.")?.startContainer.textContent).toBe(
      "The ",
    );
    expect(found("<p>breathe sea.</p>", "The sea.")).toBeUndefined();
    expect(found("<p>the seaside</p>", "the sea")).toBeUndefined();
    expect(found("<p>un<em>der</em> the sea</p>", "der the")).toBeUndefined();
  });

  it("finds a long highlight that begins or ends inside a word", () => {
    const body = "<p>Nobody walked the old mill road any more.</p>";
    expect(found(body, "alked the old mill ro")).toBe("alked the old mill ro");
    // Whole words still come first, wherever they are.
    const both = "<p>unwalked the old milled</p><p>walked the old mill</p>";
    const range = findQuote(page(both), "walked the old mill", 0);
    expect(range?.startContainer.textContent).toBe("walked the old mill");
  });

  it("picks the occurrence nearest the known position", () => {
    const body = `<p>the tide turned</p><p>${"x ".repeat(50)}</p><p>the tide turned</p>`;
    const doc = page(body);
    const paragraphs = doc.querySelectorAll("p");
    const at = (near: number) =>
      findQuote(doc, "the tide turned", near)?.startContainer.parentElement;
    expect(at(0.1)).toBe(paragraphs[0]);
    expect(at(0.9)).toBe(paragraphs[2]);
  });

  it("reads ruby and old punctuation as the search did", () => {
    expect(
      found("<p><ruby>漢<rt><span>かん</span></rt></ruby>字</p>", "漢字"),
    ).toBeDefined();
    expect(found("<p>don\u0092t go</p>", "don\u2019t go")).toBe(
      "don\u0092t go",
    );
  });

  it("returns null for nothing to find", () => {
    expect(findQuote(page("<p>abc</p>"), "")).toBeNull();
    expect(findQuote(page("<p>abc</p>"), "zzz")).toBeNull();
  });
});

function fakeView(docs: string[]) {
  return {
    book: {
      sections: docs.map((body, i) => ({
        id: `c${i}.xhtml`,
        createDocument: async () => page(body),
      })),
    },
    resolveCFI: (cfi: string) => ({
      index: cfi.includes("good") ? 1 : 99,
      anchor: (doc: Document) => doc.body,
    }),
    resolveNavigation: () => null,
    getCFI: (index: number, range?: Range) =>
      `epubcfi(${index}:${range?.toString()})`,
  };
}

describe("placeTarget", () => {
  const view = fakeView(["<p>first</p>", "<p>needle here</p>"]);

  it("takes the CFI first", async () => {
    const cfi = "epubcfi(good)";
    expect(
      await placeTarget(view, { href: "c0.xhtml", cfi, quote: "first" }),
    ).toBe(cfi);
  });

  it("uses the fraction to choose between repeats in a section", async () => {
    const twice = fakeView([
      "<p>first</p>",
      `<p>again</p><p>${"filler ".repeat(40)}</p><p>again</p>`,
    ]);
    const sections = twice.book.sections as { size?: number }[];
    sections[0].size = 100;
    sections[1].size = 300;
    const found = vi.spyOn(twice, "getCFI");
    await placeTarget(twice, {
      href: "c1.xhtml",
      quote: "again",
      fraction: 0.98,
    });
    const range = found.mock.calls[0][1]!;
    expect(range.startContainer.parentElement?.previousElementSibling).not.toBe(
      null,
    );
  });

  it("then the quote within href, the fraction, and the section", async () => {
    const stale = "epubcfi(gone)";
    expect(
      await placeTarget(view, {
        href: "c1.xhtml",
        cfi: stale,
        quote: "needle",
        fraction: 0.5,
      }),
    ).toBe("epubcfi(1:needle)");
    expect(
      await placeTarget(view, {
        href: "c0.xhtml",
        quote: "needle",
        fraction: 0.5,
      }),
    ).toEqual({ fraction: 0.5 });
    expect(await placeTarget(view, { href: "c1.xhtml", quote: "nope" })).toBe(
      1,
    );
    expect(await placeTarget(view, { href: "missing.xhtml" })).toBe(0);
  });
});

describe("comicPlace", () => {
  it("reads a page, else a fraction", () => {
    expect(comicPlace({ href: "comic-page/3" }, 10)).toBe(3);
    expect(comicPlace({ href: "comic-page/30", fraction: 1 }, 10)).toBe(9);
    expect(comicPlace({ href: "x", fraction: 0.5 }, 11)).toBe(5);
    expect(comicPlace({ href: "x" }, 10)).toBeNull();
  });
});

describe("placeHold", () => {
  it("releases once", () => {
    const released = vi.fn();
    const hold = placeHold(released);
    expect(hold.release()).toBe(false);
    hold.hold();
    expect(hold.held()).toBe(true);
    expect(hold.release()).toBe(true);
    expect(hold.release()).toBe(false);
    expect(hold.held()).toBe(false);
    expect(released).toHaveBeenCalledTimes(1);
  });
});

describe("onPlace", () => {
  it("keeps the latest request until there is a listener", () => {
    const send = (href: string) =>
      window.dispatchEvent(
        new CustomEvent("parallax-place", { detail: { href } }),
      );
    send("a");
    send("b");
    const seen = vi.fn();
    onPlace(seen);
    expect(seen.mock.calls).toEqual([[{ href: "b" }]]);
    send("c");
    expect(seen).toHaveBeenLastCalledWith({ href: "c" });
  });
});
