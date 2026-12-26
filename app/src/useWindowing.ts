import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type Key,
} from "react";
import { flushSync } from "react-dom";
import { ListHeights } from "./rowHeights";
import {
  firstItems,
  layoutWindow,
  rowTop,
  type Pin,
  type SectionPart,
  type WindowMetrics,
  type WindowView,
} from "./windowing";

/** A library or device with up to this many books is rendered whole, as before
 * windowing. A larger one is windowed however few a search leaves. */
export const WINDOW_AFTER = 200;
/** Rendered before the first measurement; more than a large window holds. */
const FIRST_ITEMS = 120;
/** Kept rendered beyond each edge, so fast scrolling doesn't reach blanks. */
const MIN_OVERSCAN = 600;
/** Re-measurings in a row without scrolling or new content before giving up,
 * so a layout that never settles can't loop. */
const MAX_PASSES = 8;

export const ITEMS = ".card, .list-row:not(.header)";
const HEADING = "[data-window-header], .series-row";

/** What all rows and sections share, as read from a drawn one. */
interface Frame {
  columns: number;
  rowGap: number;
  /** Padding above the first row. */
  padding: number;
  marginTop: number;
  sectionGap: number;
}

interface Drawn {
  element: Element;
  section: number;
  row: number;
}

function readFrame(rows: Element, section: Element): Frame {
  const grid = getComputedStyle(rows);
  const columns = grid.gridTemplateColumns?.split(" ").filter(Boolean).length;
  const outer = getComputedStyle(section);
  const marginTop = parseFloat(outer.marginTop) || 0;
  const shelves = section.hasAttribute("data-window-shelf");
  return {
    columns: grid.display === "grid" && columns ? columns : 1,
    rowGap: parseFloat(grid.rowGap) || 0,
    padding: parseFloat(grid.paddingTop) || 0,
    marginTop: shelves ? marginTop : 0,
    sectionGap: shelves
      ? Math.max(marginTop, parseFloat(outer.marginBottom) || 0)
      : 0,
  };
}

/** The drawn items of each section, with the row each is in. */
function drawnRows(
  scroller: Element,
  parts: SectionPart[],
  columns: number,
): Drawn[] {
  const drawn: Drawn[] = [];
  for (const element of scroller.querySelectorAll("[data-window-section]")) {
    const section = Number(element.getAttribute("data-window-section"));
    const part = parts.find(
      (p) => p.kind === "section" && p.section === section,
    );
    if (part?.kind !== "section") continue;
    const items = element.querySelectorAll(ITEMS);
    let at = 0;
    for (const run of part.rows) {
      if (run.kind !== "items") continue;
      for (let index = run.from; index < run.to && at < items.length; index++) {
        drawn.push({
          element: items[at++],
          section,
          row: Math.floor(index / columns),
        });
      }
    }
  }
  return drawn;
}

const sameParts = (a: SectionPart[], b: SectionPart[]) =>
  JSON.stringify(a) === JSON.stringify(b);

export interface WindowOptions {
  /** How many books there are before searching and filtering. */
  size: number;
  /** An item to keep drawn off screen besides the focused one. */
  keep?: Key | null;
  /** A name for each section, if each has a heading. */
  headings?: readonly string[];
}

/**
 * The parts of a long list to render. `start` goes on the element where the
 * first section begins, inside the `.scroll` element that scrolls it. Each
 * section's element carries its number in `data-window-section`.
 */
export function useWindowing<T>(
  sections: readonly (readonly T[])[],
  keyOf: (item: T) => Key,
  { size, keep = null, headings }: WindowOptions,
) {
  const total = sections.reduce((sum, items) => sum + items.length, 0);
  const windowed = size > WINDOW_AFTER;
  const start = useRef<HTMLElement | null>(null);
  const [caches] = useState(() => new ListHeights());
  const [measured, setMeasured] = useState<{
    frame: Frame;
    view: WindowView;
  } | null>(null);
  const [focused, setFocused] = useState<Key | null>(null);

  const counts = sections.map((items) => items.length);
  const pins: Pin[] = [];
  if (windowed) {
    for (const key of new Set([focused, keep])) {
      if (key === null) continue;
      for (let section = 0; section < sections.length; section++) {
        const index = sections[section].findIndex((x) => keyOf(x) === key);
        if (index >= 0) {
          pins.push({ section, index });
          break;
        }
      }
    }
  }
  /** The layout with the heights known now. */
  const metricsFor = (frame: Frame): WindowMetrics => ({
    columns: frame.columns,
    rowGap: frame.rowGap,
    marginTop: frame.marginTop,
    sectionGap: frame.sectionGap,
    header: (section) =>
      frame.padding + (headings ? caches.headings.get(headings[section]) : 0),
    rowHeight: (section, row) =>
      caches.rows.get(keyOf(sections[section][row * frame.columns])),
  });
  const parts: SectionPart[] = !windowed
    ? counts.map((count, section) => ({
        kind: "section",
        section,
        rows: [{ kind: "items", from: 0, to: count }],
      }))
    : measured
      ? layoutWindow(counts, metricsFor(measured.frame), measured.view, pins)
      : firstItems(counts, FIRST_ITEMS);

  const current = {
    sections,
    keyOf,
    headings,
    counts,
    pins,
    parts,
    metricsFor,
  };
  const latest = useRef(current);
  /** What to hold in place over the next render: the end of the list, or a
   * row and where it is now. */
  const anchor = useRef<"end" | { element: Element; top: number } | null>(null);
  const passes = useRef(0);
  /** Set while the coming render is one this hook asked for. */
  const ours = useRef(false);

  /** Measures what's drawn and renders again if the layout changed. */
  const update = useCallback(
    (immediately: boolean) => {
      const marker = start.current;
      const scroller = marker?.closest<HTMLElement>(".scroll");
      // A hidden tab measures as nothing: keep what it showed.
      if (!marker || !scroller || scroller.clientHeight === 0) return;
      const { sections, keyOf, headings, counts, pins, parts, metricsFor } =
        latest.current;
      const first = scroller.querySelector(
        "[data-window-section] .card, [data-window-section] .list-row",
      );
      const rowsElement = first?.closest("[data-window-rows]");
      const sectionElement = first?.closest("[data-window-section]");
      if (!rowsElement || !sectionElement) return;
      const frame = readFrame(rowsElement, sectionElement);
      const layout = `${scroller.clientWidth}:${frame.columns}:${!!headings}`;
      const relaid = caches.relay(layout);

      // Fractional heights: rounded ones drift by pixels over hundreds of rows.
      const drawn = drawnRows(scroller, parts, frame.columns);
      const viewTop = scroller.getBoundingClientRect().top;
      let held: (Drawn & { top: number }) | null = null;
      const heights = new Map<Key, number>();
      for (const item of drawn) {
        const rect = item.element.getBoundingClientRect();
        if (!rect.height) continue;
        const key = keyOf(sections[item.section][item.row * frame.columns]);
        heights.set(key, Math.max(rect.height, heights.get(key) ?? 0));
        const top = rect.top - viewTop;
        if (!held && top + rect.height > 0 && top < scroller.clientHeight)
          held = { ...item, top };
      }
      if (!heights.size) return;
      for (const [key, height] of heights) caches.rows.set(key, height);
      if (headings) {
        for (const element of scroller.querySelectorAll(
          "[data-window-section]",
        )) {
          const height = element
            .querySelector(HEADING)
            ?.getBoundingClientRect().height;
          const name =
            headings[Number(element.getAttribute("data-window-section"))];
          if (height) caches.headings.set(name, height);
        }
      }

      const metrics = metricsFor(frame);
      // Where the first section's top edge is, in the scroller's content.
      const origin =
        marker.getBoundingClientRect().top -
        viewTop +
        scroller.scrollTop +
        (marker.hasAttribute("data-window-section") ? 0 : metrics.marginTop);
      // Where the view will be once the row on screen is held where it is:
      // corrected heights above it move everything, the view included.
      if (relaid) held = null;
      // Someone at the end stays there, however tall the rows there turn out.
      const atEnd =
        !relaid &&
        scroller.scrollTop > 0 &&
        scroller.scrollHeight > scroller.clientHeight &&
        scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop <= 1;
      // Past the end of the list shows its end.
      const at = atEnd
        ? Number.MAX_SAFE_INTEGER
        : held
          ? rowTop(counts, metrics, held.section, held.row) - held.top
          : scroller.scrollTop - origin;
      const overscan = Math.max(MIN_OVERSCAN, scroller.clientHeight);
      const view = {
        top: at - overscan,
        bottom: at + scroller.clientHeight + overscan,
      };
      if (sameParts(parts, layoutWindow(counts, metrics, view, pins))) return;
      if (passes.current >= MAX_PASSES) return;
      passes.current++;
      ours.current = true;
      anchor.current = atEnd
        ? "end"
        : held && {
            element: held.element,
            top: held.element.getBoundingClientRect().top,
          };
      if (immediately) flushSync(() => setMeasured({ frame, view }));
      else setMeasured({ frame, view });
    },
    [caches],
  );

  // After every render: first hold the row in place, then measure again, as
  // the items, width or selection may have moved rows.
  useLayoutEffect(() => {
    latest.current = current;
    const held = anchor.current;
    anchor.current = null;
    const scroller = start.current?.closest<HTMLElement>(".scroll");
    if (held === "end" && scroller) {
      const end = scroller.scrollHeight - scroller.clientHeight;
      if (Math.abs(end - scroller.scrollTop) >= 0.5) scroller.scrollTop = end;
    } else if (held && held !== "end" && held.element.isConnected && scroller) {
      const moved = held.element.getBoundingClientRect().top - held.top;
      if (Math.abs(moved) >= 0.5) scroller.scrollTop += moved;
    }
    if (!ours.current) passes.current = 0;
    ours.current = false;
    if (windowed) update(false);
  });
  useLayoutEffect(() => {
    const scroller = start.current?.closest<HTMLElement>(".scroll");
    if (!windowed || !scroller) return;
    // The rows are held in place here, not by the browser as well.
    scroller.style.overflowAnchor = "none";
    const measureAfresh = (immediately: boolean) => {
      passes.current = 0;
      update(immediately);
    };
    // At once, so a scrolled-to row is never painted blank.
    const onScroll = () => measureAfresh(true);
    scroller.addEventListener("scroll", onScroll, { passive: true });
    const resized =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => measureAfresh(false));
    resized?.observe(scroller);
    return () => {
      scroller.style.overflowAnchor = "";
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
        setFocused(keyOf(sections[section][run.from + position]));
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
