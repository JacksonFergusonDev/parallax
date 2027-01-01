import { describe, expect, it } from "vitest";
import type { SectionExtent } from "../api/bindings";
import { chapterMarks, duration, pageCount, whereabouts } from "./progress";

describe("time and page formatting", () => {
  it("reads naturally", () => {
    expect(duration(0.2)).toBe("less than a minute");
    expect(duration(4.4)).toBe("4 min");
    expect(duration(60)).toBe("1 h");
    expect(duration(201)).toBe("3 h 21 min");
    expect(pageCount(0.2)).toBe("1 page");
    expect(pageCount(1)).toBe("1 page");
    expect(pageCount(12.4)).toBe("12 pages");
  });

  it("falls back to foliate estimates when section extents are absent", () => {
    expect(
      whereabouts({
        cfi: "x",
        fraction: 0.5,
        pageItem: { label: " 214 ", href: "p.xhtml#p214" },
        time: { section: 12, total: 190 },
      }),
    ).toEqual({
      page: "p. 214",
      chapterLeft: "12 min left in chapter",
      chapterPages: null,
      bookLeft: "About 3 h 10 min left in the book",
      bookPages: null,
    });
    expect(whereabouts({ cfi: "x", fraction: 0 })).toEqual({
      page: null,
      chapterLeft: null,
      chapterPages: null,
      bookLeft: null,
      bookPages: null,
    });
    expect(
      whereabouts({ cfi: "x", fraction: 0, time: { section: NaN, total: 3 } })
        .chapterLeft,
    ).toBeNull();
  });
});

describe("word-count reading time and remaining pages", () => {
  const sections: SectionExtent[] = [
    { href: "c0.xhtml", words: 1500, is_image_page: false, linear: true },
    { href: "c1.xhtml", words: 3000, is_image_page: false, linear: true },
    { href: "c2.xhtml", words: 4500, is_image_page: false, linear: true },
    { href: "notes.xhtml", words: 2000, is_image_page: false, linear: false },
  ];

  it("estimates chapter and book time and pages excluding non-linear sections", () => {
    // At the start of chapter 1 (1500 words = 6 min, 5 pages); book = 9000 linear words (36 min, 30 pages).
    const start = whereabouts(
      { cfi: "x", fraction: 0, section: { current: 0, total: 4 } },
      {
        sections,
        chapterStarts: [0, 1, 2],
        sectionFraction: 0,
        currentHref: "c0.xhtml",
      },
    );
    expect(start).toEqual({
      page: null,
      chapterLeft: "~6 min left in chapter",
      chapterPages: "5 pages left in chapter",
      bookLeft: "~36 min left in book",
      bookPages: "30 pages left in book",
    });

    // Halfway through chapter 1: 750 words left in chapter (3 min, 3 pages); 8250 in book (33 min, 28 pages).
    const mid = whereabouts(
      { cfi: "x", fraction: 0.1, section: { current: 0, total: 4 } },
      {
        sections,
        chapterStarts: [0, 1, 2],
        sectionFraction: 0.5,
        currentHref: "c0.xhtml",
      },
    );
    expect(mid.chapterLeft).toBe("~3 min left in chapter");
    expect(mid.chapterPages).toBe("3 pages left in chapter");
    expect(mid.bookLeft).toBe("~33 min left in book");
    expect(mid.bookPages).toBe("28 pages left in book");
  });

  it("sums multi-section chapters up to the next TOC chapter start", () => {
    // Chapter 1 spans c0 + c1 (starts at 0, next start at 2).
    const res = whereabouts(
      { cfi: "x", fraction: 0, section: { current: 0, total: 4 } },
      {
        sections,
        chapterStarts: [0, 2],
        sectionFraction: 0,
        currentHref: "c0.xhtml",
      },
    );
    // 1500 + 3000 = 4500 words -> 18 min, 15 pages.
    expect(res.chapterLeft).toBe("~18 min left in chapter");
    expect(res.chapterPages).toBe("15 pages left in chapter");
  });

  it("handles empty sections, short books, end of chapter, and fixed-layout image sections", () => {
    // Empty section at start of a short book.
    const shortBook: SectionExtent[] = [
      { href: "blank.xhtml", words: 0, is_image_page: false, linear: true },
      { href: "short.xhtml", words: 100, is_image_page: false, linear: true },
    ];
    const onBlank = whereabouts(
      { cfi: "x", fraction: 0, section: { current: 0, total: 2 } },
      { sections: shortBook, chapterStarts: [0, 1], sectionFraction: 0 },
    );
    expect(onBlank.chapterLeft).toBeNull();
    expect(onBlank.bookLeft).toBe("less than a minute left in book");
    expect(onBlank.bookPages).toBe("1 page left in book");

    // End of chapter (sectionFraction = 1).
    const atEnd = whereabouts(
      { cfi: "x", fraction: 0.5, section: { current: 0, total: 4 } },
      { sections, chapterStarts: [0, 1, 2], sectionFraction: 1 },
    );
    expect(atEnd.chapterLeft).toBe("End of chapter");
    expect(atEnd.bookLeft).toBe("~30 min left in book");

    // Fixed-layout / image-only book.
    const pictureBook: SectionExtent[] = [
      { href: "p1.xhtml", words: 10, is_image_page: true, linear: true },
      { href: "p2.xhtml", words: 5, is_image_page: true, linear: true },
      { href: "p3.xhtml", words: 0, is_image_page: true, linear: true },
      { href: "p4.xhtml", words: 0, is_image_page: true, linear: true },
    ];
    const onPic = whereabouts(
      { cfi: "x", fraction: 0, section: { current: 0, total: 4 } },
      {
        sections: pictureBook,
        chapterStarts: [0, 1, 2, 3],
        sectionFraction: 0,
      },
    );
    expect(onPic.chapterLeft).toBe("less than a minute left in chapter");
    expect(onPic.chapterPages).toBe("1 page left in chapter");
    expect(onPic.bookLeft).toBe("~2 min left in book");
    expect(onPic.bookPages).toBe("4 pages left in book");
  });

  it("handles duplicate spine hrefs accurately using index alignment", () => {
    const repeated: SectionExtent[] = [
      {
        href: "interlude.xhtml",
        words: 1000,
        is_image_page: false,
        linear: true,
      },
      { href: "ch1.xhtml", words: 2500, is_image_page: false, linear: true },
      {
        href: "interlude.xhtml",
        words: 1000,
        is_image_page: false,
        linear: true,
      },
    ];
    const second = whereabouts(
      { cfi: "x", fraction: 0.8, section: { current: 2, total: 3 } },
      {
        sections: repeated,
        chapterStarts: [0, 1, 2],
        sectionFraction: 0,
        currentHref: "interlude.xhtml",
      },
    );
    expect(second.bookLeft).toBe("~4 min left in book");
    expect(second.chapterLeft).toBe("~4 min left in chapter");
  });
});

describe("chapter marks", () => {
  const fractions = [0, 0.1, 0.105, 0.4, 0.8, 1];

  it("marks where each chapter starts, in order", () => {
    expect(chapterMarks([3, 1, 4], fractions)).toEqual([0.1, 0.4, 0.8]);
  });

  it("leaves out the ends, repeats and marks too close together", () => {
    expect(chapterMarks([0, 1, 1, 2, 5, 9], fractions)).toEqual([0.1]);
  });
});
