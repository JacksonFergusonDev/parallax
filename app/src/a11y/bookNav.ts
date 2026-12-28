// 2D keyboard navigation for cover grids, series shelves and list views.
// Pure index math lives here so grid, shelf and list movements can be tested
// independently of layout and windowing.

export interface BookPos {
  section: number;
  index: number;
}

export type NavKey =
  "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End";

export function isNavKey(key: string): key is NavKey {
  return (
    key === "ArrowLeft" ||
    key === "ArrowRight" ||
    key === "ArrowUp" ||
    key === "ArrowDown" ||
    key === "Home" ||
    key === "End"
  );
}

function nextNonEmpty(counts: readonly number[], from: number): number {
  for (let s = from; s < counts.length; s++) {
    if (counts[s] > 0) return s;
  }
  return -1;
}

function prevNonEmpty(counts: readonly number[], from: number): number {
  for (let s = from; s >= 0; s--) {
    if (counts[s] > 0) return s;
  }
  return -1;
}

/**
 * Next position for an arrow, Home or End key across one or more sections.
 * Returns `null` when the key does not apply to `mode` (Left/Right in a list)
 * or there are no items. Clamps at the first and last items.
 */
export function nextBookPos(
  counts: readonly number[],
  current: BookPos,
  columns: number,
  mode: "grid" | "list",
  key: NavKey,
): BookPos | null {
  const first = nextNonEmpty(counts, 0);
  if (first < 0) return null;
  const last = prevNonEmpty(counts, counts.length - 1);

  if (key === "Home") return { section: first, index: 0 };
  if (key === "End") return { section: last, index: counts[last] - 1 };

  const count = counts[current.section] ?? 0;
  if (count === 0) return { section: first, index: 0 };

  if (mode === "list") {
    if (key === "ArrowLeft" || key === "ArrowRight") return null;
    if (key === "ArrowDown") {
      if (current.index + 1 < count) {
        return { section: current.section, index: current.index + 1 };
      }
      const next = nextNonEmpty(counts, current.section + 1);
      return next >= 0 ? { section: next, index: 0 } : current;
    }
    // ArrowUp
    if (current.index > 0) {
      return { section: current.section, index: current.index - 1 };
    }
    const prev = prevNonEmpty(counts, current.section - 1);
    return prev >= 0 ? { section: prev, index: counts[prev] - 1 } : current;
  }

  // mode === "grid"
  const cols = Math.max(1, columns);
  if (key === "ArrowRight") {
    if (current.index + 1 < count) {
      return { section: current.section, index: current.index + 1 };
    }
    const next = nextNonEmpty(counts, current.section + 1);
    return next >= 0 ? { section: next, index: 0 } : current;
  }
  if (key === "ArrowLeft") {
    if (current.index > 0) {
      return { section: current.section, index: current.index - 1 };
    }
    const prev = prevNonEmpty(counts, current.section - 1);
    return prev >= 0 ? { section: prev, index: counts[prev] - 1 } : current;
  }

  const row = Math.floor(current.index / cols);
  const col = current.index % cols;
  if (key === "ArrowDown") {
    const totalRows = Math.ceil(count / cols);
    if (row + 1 < totalRows) {
      return {
        section: current.section,
        index: Math.min(current.index + cols, count - 1),
      };
    }
    const next = nextNonEmpty(counts, current.section + 1);
    return next >= 0
      ? { section: next, index: Math.min(col, counts[next] - 1) }
      : current;
  }

  // ArrowUp
  if (row > 0) {
    return { section: current.section, index: current.index - cols };
  }
  const prev = prevNonEmpty(counts, current.section - 1);
  if (prev < 0) return current;
  const prevCount = counts[prev];
  const lastRowStart = Math.floor((prevCount - 1) / cols) * cols;
  return {
    section: prev,
    index: Math.min(lastRowStart + col, prevCount - 1),
  };
}

/** Reads the rendered column count of a CSS grid element. */
export function gridColumns(
  gridElement: Element | null,
  itemSelector: string,
): number {
  if (!gridElement) return 1;
  const style = getComputedStyle(gridElement);
  if (style.display === "grid") {
    const raw = style.gridTemplateColumns?.trim();
    if (raw && raw !== "none" && !raw.includes("repeat(")) {
      const tracks = raw.split(/\s+/).filter(Boolean);
      if (tracks.length > 0) return tracks.length;
    }
  }
  const items = gridElement.querySelectorAll(itemSelector);
  if (items.length < 2) return 1;
  const firstRect = items[0].getBoundingClientRect();
  if (firstRect.height <= 0) return 1;
  let cols = 1;
  for (let i = 1; i < items.length; i++) {
    const rect = items[i].getBoundingClientRect();
    if (Math.abs(rect.top - firstRect.top) < firstRect.height / 2) cols++;
    else break;
  }
  return cols;
}
