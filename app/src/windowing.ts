// Which parts of a long grid or list need to be in the DOM. Items are laid out
// in rows of equal height, in one or more sections (series shelves, list row
// groups). Everything else is stood in for by blank space of the same height,
// so scrolling, the scrollbar and saved positions behave as with every item.

export interface WindowMetrics {
  /** Items in a row. */
  columns: number;
  /** A row's height plus the gap under it. */
  pitch: number;
  /** The gap between rows, which the last row of a section doesn't have. */
  rowGap: number;
  /** Space in a section above its first row, such as its heading. */
  header: number;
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
  pin: Pin | null = null,
): SectionPart[] {
  const end = contentHeight(counts, m);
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
    const rows = Math.ceil(count / m.columns);
    const height = sectionHeight(count, m);
    const bottom = top + height;
    const visible = bottom > view.top && top < view.bottom;
    const pinned = pin?.section === section && pin.index < count;
    if (!visible && !pinned) {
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
      const first = Math.floor((view.top - top - m.header) / m.pitch);
      const last = Math.ceil((view.bottom - top - m.header) / m.pitch);
      ranges.push([clamp(first, rows), clamp(last, rows)]);
    }
    if (pinned) {
      const row = Math.floor(pin.index / m.columns);
      ranges.push([row, row + 1]);
    }
    parts.push({
      kind: "section",
      section,
      rows: rowParts(ranges, rows, count, m),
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

function sectionHeight(count: number, m: WindowMetrics) {
  const rows = Math.ceil(count / m.columns);
  return m.header + rows * m.pitch - (rows ? m.rowGap : 0);
}

const contentHeight = (counts: readonly number[], m: WindowMetrics) =>
  counts.reduce(
    (sum, count) => sum + sectionHeight(count, m),
    m.sectionGap * Math.max(0, counts.length - 1),
  );

const clamp = (row: number, rows: number) => Math.min(rows, Math.max(0, row));

function rowParts(
  ranges: [number, number][],
  rows: number,
  count: number,
  m: WindowMetrics,
): RowPart[] {
  const parts: RowPart[] = [];
  let done = 0;
  const space = (until: number, key: string) => {
    if (until > done)
      parts.push({
        kind: "space",
        key,
        height: (until - done) * m.pitch - m.rowGap,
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
