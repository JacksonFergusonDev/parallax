// Which parts of a long grid or list need to be in the DOM. Items are laid out
// in rows, each of its own height, in one or more sections (series shelves, list row
// groups). Everything else is stood in for by blank space of the same height,
// so scrolling, the scrollbar and saved positions behave as with every item.

export interface WindowMetrics {
  /** Items in a row. */
  columns: number;
  /** The gap between rows. */
  rowGap: number;
  /** Space in a section above its first row, such as its heading. */
  header: (section: number) => number;
  /** A row's height, without the gap under it. */
  rowHeight: (section: number, row: number) => number;
  /** A section's top margin, and the space between two sections. */
  marginTop: number;
  sectionGap: number;
}

export interface WindowView {
  /** The visible stretch, measured from the top of the first section. */
  top: number;
  bottom: number;
}

/** Rows of a section: some rendered, the rest as blank space. */
export type RowPart =
  | { kind: "items"; from: number; to: number }
  | { kind: "space"; key: string; height: number };

export type SectionPart =
  | { kind: "section"; section: number; rows: RowPart[] }
  | { kind: "space"; key: string; height: number };

/** An item kept rendered however far it scrolls, such as the focused one. */
export interface Pin {
  section: number;
  index: number;
}

export function layoutWindow(
  counts: readonly number[],
  m: WindowMetrics,
  view: WindowView,
  pins: readonly Pin[] = [],
): SectionPart[] {
  const sections = counts.map((count, section) =>
    measureRows(count, m, section),
  );
  const end = sections.reduce(
    (sum, s) => sum + s.height,
    m.sectionGap * Math.max(0, counts.length - 1),
  );
  // A list that just got shorter is still scrolled past its end until the
  // browser catches up: show the end.
  if (view.top >= end) {
    view = { top: end - (view.bottom - view.top), bottom: end };
  }
  const parts: SectionPart[] = [];
  let top = 0;
  /** Where the run of skipped sections began, if one is open. */
  let skippedFrom: number | null = null;
  let renderedBottom = 0;
  counts.forEach((count, section) => {
    const { offsets, header, height } = sections[section];
    const rows = offsets.length - 1;
    const bottom = top + height;
    const visible = bottom > view.top && top < view.bottom;
    const pinned = pins.filter((p) => p.section === section && p.index < count);
    if (!visible && !pinned.length) {
      skippedFrom ??= top;
      top = bottom + m.sectionGap;
      return;
    }
    if (skippedFrom !== null) {
      // The next section brings its own top margin, which no longer
      // collapses into the gap before it once space stands between them.
      const lead = parts.length ? m.marginTop : 0;
      parts.push({
        kind: "space",
        key: `before-${section}`,
        height: Math.max(0, top - skippedFrom - lead),
      });
      skippedFrom = null;
    }
    const ranges: [number, number][] = [];
    if (visible) {
      const from = view.top - top - header;
      const to = view.bottom - top - header;
      // Rows ending above the view, and rows starting above its bottom.
      ranges.push([
        countBelow(rows, (r) => offsets[r + 1] <= from),
        countBelow(rows, (r) => offsets[r] < to),
      ]);
    }
    for (const pin of pinned) {
      const row = Math.floor(pin.index / m.columns);
      ranges.push([row, row + 1]);
    }
    parts.push({
      kind: "section",
      section,
      rows: rowParts(ranges, offsets, count, m),
    });
    renderedBottom = bottom;
    top = bottom + m.sectionGap;
  });
  if (skippedFrom !== null) {
    const end = top - m.sectionGap;
    parts.push({
      kind: "space",
      key: "after",
      // After the last section drawn, its margin already makes the gap.
      height: Math.max(0, end - (parts.length ? renderedBottom : 0)),
    });
  }
  return parts;
}

/** Where a row starts, from the top of the first section. */
export function rowTop(
  counts: readonly number[],
  m: WindowMetrics,
  section: number,
  row: number,
): number {
  let top = 0;
  for (let s = 0; s < section; s++)
    top += measureRows(counts[s], m, s).height + m.sectionGap;
  const { offsets, header } = measureRows(counts[section], m, section);
  return top + header + offsets[row];
}

/** A section's heading, where each of its rows starts below it (one more
 * entry than rows, each including the gap under a row), and its height. */
function measureRows(count: number, m: WindowMetrics, section: number) {
  const rows = Math.ceil(count / m.columns);
  const offsets = [0];
  for (let row = 0; row < rows; row++)
    offsets.push(offsets[row] + m.rowHeight(section, row) + m.rowGap);
  const header = m.header(section);
  return {
    offsets,
    header,
    height: header + offsets[rows] - (rows ? m.rowGap : 0),
  };
}

/** How many of the first `length` indexes pass a test that only the first
 * ones do. */
function countBelow(length: number, passes: (i: number) => boolean) {
  let low = 0;
  let high = length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (passes(middle)) low = middle + 1;
    else high = middle;
  }
  return low;
}

function rowParts(
  ranges: [number, number][],
  offsets: number[],
  count: number,
  m: WindowMetrics,
): RowPart[] {
  const rows = offsets.length - 1;
  const parts: RowPart[] = [];
  let done = 0;
  const space = (until: number, key: string) => {
    if (until > done)
      parts.push({
        kind: "space",
        key,
        height: offsets[until] - offsets[done] - m.rowGap,
      });
  };
  ranges.sort((a, b) => a[0] - b[0]);
  for (const [from, to] of ranges) {
    if (to <= Math.max(from, done)) continue;
    const start = Math.max(from, done);
    space(start, `gap-${parts.length}`);
    const last = parts.at(-1);
    const end = Math.min(count, to * m.columns);
    if (last?.kind === "items" && start === done) last.to = end;
    else parts.push({ kind: "items", from: start * m.columns, to: end });
    done = to;
  }
  space(rows, "rest");
  return parts;
}

/** The first `limit` items, shown until the layout can be measured. */
export function firstItems(
  counts: readonly number[],
  limit: number,
): SectionPart[] {
  const parts: SectionPart[] = [];
  let left = limit;
  for (let section = 0; section < counts.length && left > 0; section++) {
    const to = Math.min(left, counts[section]);
    parts.push({
      kind: "section",
      section,
      rows: [{ kind: "items", from: 0, to }],
    });
    left -= to;
  }
  return parts;
}
