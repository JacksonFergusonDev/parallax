import { describe, expect, it } from "vitest";
import {
  firstItems,
  layoutWindow,
  type SectionPart,
  type WindowMetrics,
} from "./windowing";

const even = (header: number, rowHeight = 80): WindowMetrics => ({
  columns: 4,
  rowGap: 20,
  header: () => header,
  rowHeight: () => rowHeight,
  marginTop: 0,
  sectionGap: 0,
});
const grid = even(10);
const shelves = { ...even(30), marginTop: 16, sectionGap: 24 };

/** Where the parts end, laid out as a browser would with their margins. */
function height(counts: number[], m: WindowMetrics, parts: SectionPart[]) {
  let y = 0;
  let margin = 0;
  for (const part of parts) {
    if (part.kind === "space") {
      y += margin + part.height;
      margin = 0;
      continue;
    }
    const rows = Math.ceil(counts[part.section] / m.columns);
    let inner = m.header(part.section);
    for (const run of part.rows)
      if (run.kind === "space") inner += run.height + m.rowGap;
      else
        for (let item = run.from; item < run.to; item += m.columns)
          inner += m.rowHeight(part.section, item / m.columns) + m.rowGap;
    y += Math.max(margin, m.marginTop) + inner - (rows ? m.rowGap : 0);
    margin = m.sectionGap;
  }
  return y + margin;
}

/** The same, with every item rendered. */
const full = (counts: number[], m: WindowMetrics) =>
  counts.reduce((sum, n, section) => {
    let y = sum + m.header(section) - m.rowGap;
    for (let row = 0; row < Math.ceil(n / m.columns); row++)
      y += m.rowHeight(section, row) + m.rowGap;
    return y + m.sectionGap;
  }, m.marginTop);

const rendered = (parts: SectionPart[]) =>
  parts.flatMap((p) =>
    p.kind === "section"
      ? p.rows.flatMap((r) =>
          r.kind === "items" ? [[p.section, r.from, r.to]] : [],
        )
      : [],
  );

describe("layoutWindow", () => {
  it("renders only the rows in view and keeps the height", () => {
    const parts = layoutWindow([10_000], grid, { top: 5000, bottom: 5600 });
    const [[, from, to]] = rendered(parts);
    expect(from % grid.columns).toBe(0);
    expect(to - from).toBeLessThanOrEqual(8 * grid.columns);
    expect(height([10_000], grid, parts)).toBe(full([10_000], grid));
  });

  it("stops at both ends, and at a part-filled last row", () => {
    expect(
      rendered(layoutWindow([10], grid, { top: -999, bottom: 99_999 })),
    ).toEqual([[0, 0, 10]]);
  });

  it("replaces whole sections out of view with space of their height", () => {
    const counts = Array.from({ length: 500 }, (_, i) => 1 + (i % 9));
    for (const top of [0, 7000, full(counts, shelves) - 400]) {
      const parts = layoutWindow(counts, shelves, { top, bottom: top + 800 });
      expect(rendered(parts).length).toBeLessThan(12);
      expect(parts.length).toBeLessThan(15);
      expect(height(counts, shelves, parts)).toBe(full(counts, shelves));
    }
  });

  it("shows the end of a list that shrank below the scroll position", () => {
    const parts = layoutWindow([80], grid, { top: 90_000, bottom: 91_000 });
    expect(rendered(parts)).toEqual([[0, 36, 80]]);
  });

  it("keeps a pinned item's row, far from view", () => {
    const counts = [400, 400];
    const view = { top: 0, bottom: 500 };
    const parts = layoutWindow(counts, grid, view, [
      { section: 1, index: 201 },
    ]);
    expect(rendered(parts)).toContainEqual([1, 200, 204]);
    expect(height(counts, grid, parts)).toBe(full(counts, grid));
    // In view already, it isn't rendered twice.
    const near = layoutWindow(counts, grid, view, [{ section: 0, index: 1 }]);
    expect(rendered(near)).toEqual([[0, 0, 20]]);
  });

  it("adds up rows and headings of different heights", () => {
    const uneven: WindowMetrics = {
      ...shelves,
      header: (section) => (section % 3 ? 30 : 52),
      rowHeight: (section, row) => ((section + row) % 7 ? 80 : 94),
    };
    const counts = Array.from({ length: 80 }, (_, i) => 1 + ((i * 13) % 40));
    for (let top = 0; top < full(counts, uneven); top += 211) {
      const parts = layoutWindow(counts, uneven, { top, bottom: top + 800 });
      expect(rendered(parts).length).toBeGreaterThan(0);
      expect(height(counts, uneven, parts)).toBe(full(counts, uneven));
    }
  });

  it("shows the first items before anything is measured", () => {
    expect(rendered(firstItems([30, 200, 50], 100))).toEqual([
      [0, 0, 30],
      [1, 0, 70],
    ]);
  });
});
