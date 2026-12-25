import { describe, expect, it } from "vitest";
import {
  firstItems,
  layoutWindow,
  type SectionPart,
  type WindowMetrics,
} from "./windowing";

const grid: WindowMetrics = {
  columns: 4,
  pitch: 100,
  rowGap: 20,
  header: 10,
  marginTop: 0,
  sectionGap: 0,
};
const shelves = { ...grid, header: 30, marginTop: 16, sectionGap: 24 };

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
    let inner = m.header;
    for (const run of part.rows)
      inner +=
        run.kind === "space"
          ? run.height + m.rowGap
          : Math.ceil((run.to - run.from) / m.columns) * m.pitch;
    const rows = Math.ceil(counts[part.section] / m.columns);
    y += Math.max(margin, m.marginTop) + inner - (rows ? m.rowGap : 0);
    margin = m.sectionGap;
  }
  return y + margin;
}

/** The same, with every item rendered. */
const full = (counts: number[], m: WindowMetrics) =>
  m.marginTop +
  counts.reduce(
    (sum, n) => sum + m.header + Math.ceil(n / m.columns) * m.pitch - m.rowGap,
    m.sectionGap * counts.length,
  );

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
    const parts = layoutWindow(counts, grid, view, { section: 1, index: 201 });
    expect(rendered(parts)).toContainEqual([1, 200, 204]);
    expect(height(counts, grid, parts)).toBe(full(counts, grid));
    // In view already, it isn't rendered twice.
    const near = layoutWindow(counts, grid, view, { section: 0, index: 1 });
    expect(rendered(near)).toEqual([[0, 0, 20]]);
  });

  it("shows the first items before anything is measured", () => {
    expect(rendered(firstItems([30, 200, 50], 100))).toEqual([
      [0, 0, 30],
      [1, 0, 70],
    ]);
  });
});
