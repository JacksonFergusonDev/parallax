import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type Key,
} from "react";
import { flushSync } from "react-dom";
import {
  firstItems,
  layoutWindow,
  type Pin,
  type SectionPart,
  type WindowMetrics,
  type WindowView,
} from "./windowing";

/** Up to this many items, everything is rendered, as before windowing. */
export const WINDOW_AFTER = 200;
/** Rendered before the first measurement; more than a large window holds. */
const FIRST_ITEMS = 120;
/** Kept rendered beyond each edge, so fast scrolling doesn't reach blanks. */
const MIN_OVERSCAN = 600;

export const ITEMS = ".card, .list-row:not(.header)";

/** Reads the layout of what's rendered; null while there's nothing to read,
 * as in a hidden tab. */
function measure(scroller: HTMLElement): WindowMetrics | null {
  const item = scroller.querySelector(
    "[data-window-section] .card, [data-window-section] .list-row",
  );
  const section = item?.closest<HTMLElement>("[data-window-section]");
  const rows = item?.closest<HTMLElement>("[data-window-rows]");
  // Fractional heights: rounded ones drift by pixels over hundreds of rows.
  const height = item?.getBoundingClientRect().height;
  if (!section || !rows || !height) return null;
  const grid = getComputedStyle(rows);
  const columns = grid.gridTemplateColumns?.split(" ").filter(Boolean).length;
  const rowGap = parseFloat(grid.rowGap) || 0;
  const outer = getComputedStyle(section);
  const marginTop = parseFloat(outer.marginTop) || 0;
  const heading = section.querySelector<HTMLElement>(
    "[data-window-header], .series-row",
  );
  const shelves = section.hasAttribute("data-window-shelf");
  return {
    columns: grid.display === "grid" && columns ? columns : 1,
    pitch: height + rowGap,
    rowGap,
    header:
      (heading?.getBoundingClientRect().height ?? 0) +
      (parseFloat(grid.paddingTop) || 0),
    marginTop: shelves ? marginTop : 0,
    sectionGap: shelves
      ? Math.max(marginTop, parseFloat(outer.marginBottom) || 0)
      : 0,
  };
}

const sameParts = (a: SectionPart[], b: SectionPart[]) =>
  JSON.stringify(a) === JSON.stringify(b);

/**
 * The parts of a long list to render. `start` goes on the element where the
 * first section begins, inside the `.scroll` element that scrolls it.
 */
export function useWindowing<T>(
  sections: readonly (readonly T[])[],
  keyOf: (item: T) => Key,
) {
  const total = sections.reduce((sum, items) => sum + items.length, 0);
  const windowed = total > WINDOW_AFTER;
  const start = useRef<HTMLElement | null>(null);
  const [measured, setMeasured] = useState<{
    metrics: WindowMetrics;
    view: WindowView;
  } | null>(null);
  const [pinned, setPinned] = useState<Key | null>(null);

  const counts = sections.map((items) => items.length);
  let pin: Pin | null = null;
  if (windowed && pinned !== null) {
    for (let section = 0; section < sections.length && !pin; section++) {
      const index = sections[section].findIndex((x) => keyOf(x) === pinned);
      if (index >= 0) pin = { section, index };
    }
  }
  const parts: SectionPart[] = !windowed
    ? counts.map((count, section) => ({
        kind: "section",
        section,
        rows: [{ kind: "items", from: 0, to: count }],
      }))
    : measured
      ? layoutWindow(counts, measured.metrics, measured.view, pin)
      : firstItems(counts, FIRST_ITEMS);

  const latest = useRef({ counts, pin, parts, metrics: measured?.metrics });
  useLayoutEffect(() => {
    latest.current = { counts, pin, parts, metrics: measured?.metrics };
  });

  /** Reads the scroll position and layout, rendering only on a change. */
  const update = useCallback((immediately: boolean) => {
    const marker = start.current;
    const scroller = marker?.closest<HTMLElement>(".scroll");
    // A hidden tab measures as nothing: keep what it showed.
    if (!marker || !scroller || scroller.clientHeight === 0) return;
    // The last measurements stand if nothing rendered is left to measure.
    const metrics = measure(scroller) ?? latest.current.metrics;
    if (!metrics) return;
    // Where the first section's top edge is, in the scroller's content.
    const origin =
      marker.getBoundingClientRect().top -
      scroller.getBoundingClientRect().top +
      scroller.scrollTop +
      (marker.hasAttribute("data-window-section") ? 0 : metrics.marginTop);
    const overscan = Math.max(MIN_OVERSCAN, scroller.clientHeight);
    const at = scroller.scrollTop - origin;
    const view = {
      top: at - overscan,
      bottom: at + scroller.clientHeight + overscan,
    };
    const { counts, pin, parts } = latest.current;
    if (sameParts(parts, layoutWindow(counts, metrics, view, pin))) return;
    if (immediately) flushSync(() => setMeasured({ metrics, view }));
    else setMeasured({ metrics, view });
  }, []);

  // After every render: the items, width or selection may have moved rows.
  useLayoutEffect(() => {
    if (windowed) update(false);
  });
  useLayoutEffect(() => {
    const scroller = start.current?.closest<HTMLElement>(".scroll");
    if (!windowed || !scroller) return;
    // At once, so a scrolled-to row is never painted blank.
    const onScroll = () => update(true);
    scroller.addEventListener("scroll", onScroll, { passive: true });
    const resized =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => update(false));
    resized?.observe(scroller);
    return () => {
      scroller.removeEventListener("scroll", onScroll);
      resized?.disconnect();
    };
  }, [windowed, update]);

  /** Keeps the focused item rendered, so scrolling away keeps focus. */
  const onFocus = (e: FocusEvent, section: number) => {
    if (!windowed) return;
    const item = (e.target as Element).closest(ITEMS);
    if (!item) return;
    const rendered = [...e.currentTarget.querySelectorAll(ITEMS)];
    let position = rendered.indexOf(item);
    const part = latest.current.parts.find(
      (p) => p.kind === "section" && p.section === section,
    );
    if (position < 0 || part?.kind !== "section") return;
    for (const run of part.rows) {
      if (run.kind !== "items") continue;
      if (position < run.to - run.from) {
        setPinned(keyOf(sections[section][run.from + position]));
        return;
      }
      position -= run.to - run.from;
    }
  };

  const setStart = useCallback((element: HTMLElement | null) => {
    if (element) start.current = element;
  }, []);

  return { windowed, parts, start: setStart, onFocus, total };
}
