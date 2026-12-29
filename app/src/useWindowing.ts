import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type Key,
  type KeyboardEvent,
} from "react";
import { flushSync } from "react-dom";
import { gridColumns, isNavKey, nextBookPos } from "./a11y/bookNav";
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
  index: number;
  row: number;
}

/** Reference count of active windowing hooks per scrolling element so multiple
 * instances sharing a scroller do not clobber `overflowAnchor`. */
const anchorLocks = new WeakMap<HTMLElement, number>();

function acquireAnchorLock(scroller: HTMLElement) {
  const count = anchorLocks.get(scroller) ?? 0;
  if (count === 0) scroller.style.overflowAnchor = "none";
  anchorLocks.set(scroller, count + 1);
}

function releaseAnchorLock(scroller: HTMLElement) {
  const count = (anchorLocks.get(scroller) ?? 1) - 1;
  if (count <= 0) {
    anchorLocks.delete(scroller);
    scroller.style.overflowAnchor = "";
  } else {
    anchorLocks.set(scroller, count);
  }
}

/** Scrolls `scroller` just enough so `target` is inside its visible box. */
function scrollElementIntoScroller(
  scroller: HTMLElement | null,
  target: HTMLElement,
) {
  if (!scroller || scroller.clientHeight <= 0) {
    target.scrollIntoView?.({ block: "nearest" });
    return;
  }
  const scrollerRect = scroller.getBoundingClientRect();
  const targetRect = target.getBoundingClientRect();
  if (targetRect.height <= 0 || scrollerRect.height <= 0) {
    target.scrollIntoView?.({ block: "nearest" });
    return;
  }
  const scrollerBottom = scrollerRect.top + scrollerRect.height;
  const targetBottom = targetRect.top + targetRect.height;
  if (targetRect.top < scrollerRect.top) {
    scroller.scrollTop = Math.max(
      0,
      scroller.scrollTop - (scrollerRect.top - targetRect.top),
    );
  } else if (targetBottom > scrollerBottom) {
    const maxScroll = Math.max(
      0,
      scroller.scrollHeight - scroller.clientHeight,
    );
    scroller.scrollTop = Math.min(
      maxScroll,
      scroller.scrollTop + (targetBottom - scrollerBottom),
    );
  }
}

function readFrame(rows: Element, section: Element): Frame {
  const grid = getComputedStyle(rows);
  const raw = grid.gridTemplateColumns?.trim();
  const columns =
    raw && raw !== "none" && !raw.includes("repeat(")
      ? raw.split(/\s+/).filter(Boolean).length
      : 0;
  const outer = getComputedStyle(section);
  const marginTop = parseFloat(outer.marginTop) || 0;
  const shelves = section.hasAttribute("data-window-shelf");
  const outerPadTop = shelves
    ? (parseFloat(outer.paddingTop) || 0) +
      (parseFloat(outer.borderTopWidth) || 0)
    : 0;
  const outerPadBottom = shelves
    ? (parseFloat(outer.paddingBottom) || 0) +
      (parseFloat(outer.borderBottomWidth) || 0)
    : 0;
  return {
    columns: grid.display === "grid" && columns ? columns : 1,
    rowGap: parseFloat(grid.rowGap) || 0,
    padding: (parseFloat(grid.paddingTop) || 0) + outerPadTop,
    marginTop: shelves ? marginTop : 0,
    sectionGap: shelves
      ? Math.max(marginTop, parseFloat(outer.marginBottom) || 0) +
        outerPadBottom
      : 0,
  };
}

/** Sections belonging to this windowed/navigable list. */
function sectionElements(marker: HTMLElement): Element[] {
  if (marker.hasAttribute("data-window-section")) return [marker];
  const parent = marker.parentElement;
  return parent ? [...parent.querySelectorAll("[data-window-section]")] : [];
}

/** The drawn items of each section, with the index and row each is in. */
function drawnRows(
  marker: HTMLElement,
  parts: SectionPart[],
  columns: number,
  itemSelector: string,
): Drawn[] {
  const drawn: Drawn[] = [];
  for (const element of sectionElements(marker)) {
    const section = Number(element.getAttribute("data-window-section"));
    const part = parts.find(
      (p) => p.kind === "section" && p.section === section,
    );
    if (part?.kind !== "section") continue;
    const items = element.querySelectorAll(itemSelector);
    let at = 0;
    for (const run of part.rows) {
      if (run.kind !== "items") continue;
      for (let index = run.from; index < run.to && at < items.length; index++) {
        drawn.push({
          element: items[at++],
          section,
          index,
          row: Math.floor(index / columns),
        });
      }
    }
  }
  return drawn;
}

/** Maps a rendered item element within a section back to its index in that section. */
function itemIndexInSection(
  sectionElement: Element,
  item: Element,
  part: SectionPart | undefined,
  itemSelector: string,
): number {
  if (part?.kind !== "section") return -1;
  const rendered = [...sectionElement.querySelectorAll(itemSelector)];
  let position = rendered.indexOf(item);
  if (position < 0) return -1;
  for (const run of part.rows) {
    if (run.kind !== "items") continue;
    if (position < run.to - run.from) return run.from + position;
    position -= run.to - run.from;
  }
  return -1;
}

const sameParts = (a: SectionPart[], b: SectionPart[]) =>
  JSON.stringify(a) === JSON.stringify(b);

export interface WindowOptions<T = unknown> {
  /** How many items there are before searching and filtering. */
  size: number;
  /** An item to keep drawn off screen besides the focused one. */
  keep?: Key | null;
  /** Extra keys to keep drawn off screen (e.g. expanded table rows). */
  extraPins?: readonly Key[];
  /** A name for each section, if each has a heading. */
  headings?: readonly string[];
  /** Ancestor selector for the scrolling element; defaults to `.scroll`. */
  scrollerSelector?: string;
  /** Selector for rendered items within a section; defaults to book cards and rows. */
  itemSelector?: string;
  /** Extra height to add to an item's measured box (e.g. a detail row under a table row). */
  extraHeight?: (element: Element) => number;
  /** Enables roving tabindex and arrow/Home/End navigation across items. */
  navigation?: "grid" | "list";
  /** Optional handler when Shift+Arrow/Home/End extends or shrinks selection. */
  onShiftSelect?: (from: T, to: T) => void;
  /** Optional handler when plain (unmodified) Arrow/Home/End moves focus. */
  onNavigate?: (to: T) => void;
}

/**
 * The parts of a long list to render. `start` goes on the element where the
 * first section begins, inside the scrolling element that scrolls it. Each
 * section's element carries its number in `data-window-section`.
 */
export function useWindowing<T>(
  sections: readonly (readonly T[])[],
  keyOf: (item: T) => Key,
  {
    size,
    keep = null,
    extraPins,
    headings,
    scrollerSelector = ".scroll",
    itemSelector = ITEMS,
    extraHeight,
    navigation,
    onShiftSelect,
    onNavigate,
  }: WindowOptions<T>,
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
  /** The roving tab stop key when `navigation` is enabled. */
  const activeKey = useRef<Key | null>(null);
  /** Target item waiting to receive DOM focus once rendered. */
  const pendingFocus = useRef<{
    key: Key;
    section: number;
    index: number;
  } | null>(null);

  const counts = sections.map((items) => items.length);
  const pins: Pin[] = [];
  if (windowed) {
    const pinnedKeys = new Set<Key>();
    if (focused !== null) pinnedKeys.add(focused);
    if (keep !== null) pinnedKeys.add(keep);
    if (extraPins) {
      for (const k of extraPins) pinnedKeys.add(k);
    }
    for (const key of pinnedKeys) {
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
    measured,
    scrollerSelector,
    itemSelector,
    extraHeight,
    navigation,
    onShiftSelect,
    onNavigate,
    windowed,
  };
  const latest = useRef(current);
  /** What to hold in place over the next render: the end of the list, or a
   * row and where it is now. */
  const anchor = useRef<"end" | { element: Element; top: number } | null>(null);
  const passes = useRef(0);
  /** Set while the coming render is one this hook asked for. */
  const ours = useRef(false);

  /** Syncs roving tabindex across rendered items and lands any pending focus. */
  const syncRoving = useCallback(() => {
    const { navigation, sections, keyOf, parts, itemSelector, windowed } =
      latest.current;
    const marker = start.current;
    if (!navigation || !marker) return;
    const drawn = drawnRows(marker, parts, 1, itemSelector);
    if (drawn.length === 0) return;

    const pending = pendingFocus.current;
    let targetEl: HTMLElement | null = null;
    let stopEl: HTMLElement | null = null;
    for (const item of drawn) {
      const el = item.element as HTMLElement;
      const key = keyOf(sections[item.section][item.index]);
      if (pending && key === pending.key) targetEl = el;
      if (activeKey.current !== null && key === activeKey.current) stopEl = el;
    }
    const chosen = targetEl ?? stopEl ?? (drawn[0].element as HTMLElement);
    for (const item of drawn) {
      const el = item.element as HTMLElement;
      const want = el === chosen ? 0 : -1;
      if (el.tabIndex !== want) el.tabIndex = want;
    }
    if (targetEl && pending) {
      pendingFocus.current = null;
      const scroller = marker.closest<HTMLElement>(
        latest.current.scrollerSelector,
      );
      targetEl.focus({ preventScroll: windowed });
      if (windowed) scrollElementIntoScroller(scroller, targetEl);
      else targetEl.scrollIntoView?.({ block: "nearest" });
    }
  }, []);

  /** Measures what's drawn and renders again if the layout changed. */
  const update = useCallback(
    (immediately: boolean) => {
      const marker = start.current;
      const {
        sections,
        keyOf,
        headings,
        counts,
        pins,
        parts,
        metricsFor,
        scrollerSelector,
        itemSelector,
        extraHeight,
      } = latest.current;
      const scroller = marker?.closest<HTMLElement>(scrollerSelector);
      // A hidden tab measures as nothing: keep what it showed.
      if (!marker || !scroller || scroller.clientHeight === 0) return;
      const firstSection = sectionElements(marker).find((el) =>
        el.querySelector(itemSelector),
      );
      const first = firstSection?.querySelector(itemSelector);
      const rowsElement = first?.closest("[data-window-rows]");
      const sectionElement = first?.closest("[data-window-section]");
      if (!rowsElement || !sectionElement) return;
      const frame = readFrame(rowsElement, sectionElement);
      const layout = `${scroller.clientWidth}:${frame.columns}:${!!headings}`;
      const relaid = caches.relay(layout);

      // Fractional heights: rounded ones drift by pixels over hundreds of rows.
      const drawn = drawnRows(marker, parts, frame.columns, itemSelector);
      const viewTop = scroller.getBoundingClientRect().top;
      let held: (Drawn & { top: number }) | null = null;
      const heights = new Map<Key, number>();
      for (const item of drawn) {
        const rect = item.element.getBoundingClientRect();
        const extra = extraHeight ? extraHeight(item.element) : 0;
        const totalHeight = rect.height + extra;
        if (!totalHeight) continue;
        const key = keyOf(sections[item.section][item.row * frame.columns]);
        heights.set(key, Math.max(totalHeight, heights.get(key) ?? 0));
        const top = rect.top - viewTop;
        if (!held && top + totalHeight > 0 && top < scroller.clientHeight)
          held = { ...item, top };
      }
      if (!heights.size) return;
      for (const [key, height] of heights) caches.rows.set(key, height);
      if (headings) {
        for (const element of sectionElements(marker)) {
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
        marker === scroller
          ? 0
          : marker.getBoundingClientRect().top -
            viewTop +
            scroller.scrollTop +
            (marker.hasAttribute("data-window-section")
              ? 0
              : metrics.marginTop);
      // Where the view will be once the row on screen is held where it is:
      // corrected heights above it move everything, the view included.
      if (relaid) held = null;
      // Someone at the end stays there, however tall the rows there turn out,
      // provided this list actually reaches the bottom of the scroller.
      const lastSection = sectionElements(marker).at(-1);
      const lastRect = lastSection?.getBoundingClientRect();
      const nearScrollerBottom =
        !lastRect ||
        lastRect.top + lastRect.height >= viewTop + scroller.clientHeight - 2;
      const atEnd =
        !relaid &&
        nearScrollerBottom &&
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

  // After every render: first hold the row in place, then sync roving tabindex
  // and measure again, as the items, width or selection may have moved rows.
  useLayoutEffect(() => {
    latest.current = current;
    const held = anchor.current;
    anchor.current = null;
    const scroller = start.current?.closest<HTMLElement>(scrollerSelector);
    if (held === "end" && scroller) {
      const end = scroller.scrollHeight - scroller.clientHeight;
      if (Math.abs(end - scroller.scrollTop) >= 0.5) scroller.scrollTop = end;
    } else if (held && held !== "end" && held.element.isConnected && scroller) {
      const moved = held.element.getBoundingClientRect().top - held.top;
      if (Math.abs(moved) >= 0.5) scroller.scrollTop += moved;
    }
    if (!ours.current) passes.current = 0;
    ours.current = false;
    syncRoving();
    if (windowed) update(false);
  });
  useLayoutEffect(() => {
    const scroller = start.current?.closest<HTMLElement>(scrollerSelector);
    if (!windowed || !scroller) return;
    // The rows are held in place here, not by the browser as well.
    acquireAnchorLock(scroller);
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
      releaseAnchorLock(scroller);
      scroller.removeEventListener("scroll", onScroll);
      resized?.disconnect();
    };
  }, [windowed, update, scrollerSelector]);

  /** Keeps the focused item rendered, and updates the roving tab stop. */
  const onFocus = (e: FocusEvent, section: number) => {
    const item = (e.target as Element).closest(itemSelector);
    if (!item) return;
    const part = latest.current.parts.find(
      (p) => p.kind === "section" && p.section === section,
    );
    const index = itemIndexInSection(e.currentTarget, item, part, itemSelector);
    if (index < 0) return;
    const key = keyOf(sections[section][index]);
    if (navigation) {
      activeKey.current = key;
      syncRoving();
    }
    if (windowed) setFocused(key);
  };

  /** Moves focus with arrow, Home and End keys across grid, shelves or list. */
  const onKeyDown = (e: KeyboardEvent, section: number) => {
    if (!navigation || !isNavKey(e.key)) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target as Element;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    const item = target.closest(itemSelector);
    if (!item || target !== item) return;
    const part = latest.current.parts.find(
      (p) => p.kind === "section" && p.section === section,
    );
    const index = itemIndexInSection(e.currentTarget, item, part, itemSelector);
    if (index < 0) return;

    const cols =
      navigation === "list"
        ? 1
        : gridColumns(
            e.currentTarget.matches("[data-window-rows]")
              ? e.currentTarget
              : e.currentTarget.querySelector("[data-window-rows]"),
            itemSelector,
          );
    const next = nextBookPos(
      counts,
      { section, index },
      cols,
      navigation,
      e.key,
    );
    if (!next) return;
    e.preventDefault();
    e.stopPropagation();

    const fromItem = sections[section][index];
    const toItem = sections[next.section][next.index];
    const targetKey = keyOf(toItem);
    activeKey.current = targetKey;

    if (e.shiftKey) {
      onShiftSelect?.(fromItem, toItem);
    } else {
      onNavigate?.(toItem);
    }

    if (next.section === section && next.index === index) return;

    const marker = start.current;
    if (!marker) return;
    const scroller = marker.closest<HTMLElement>(scrollerSelector);
    // Scroll the target row into view when windowed so the viewport follows
    // focus across off-screen jumps (e.g. Home, End, or fast vertical arrows).
    if (windowed && measured && scroller && scroller.clientHeight > 0) {
      const metrics = metricsFor(measured.frame);
      const viewTop = scroller.getBoundingClientRect().top;
      const origin =
        marker === scroller
          ? 0
          : marker.getBoundingClientRect().top -
            viewTop +
            scroller.scrollTop +
            (marker.hasAttribute("data-window-section")
              ? 0
              : metrics.marginTop);
      const targetRow = Math.floor(next.index / measured.frame.columns);
      const y = origin + rowTop(counts, metrics, next.section, targetRow);
      const h = metrics.rowHeight(next.section, targetRow);
      const maxScroll = Math.max(
        0,
        scroller.scrollHeight - scroller.clientHeight,
      );
      if (y < scroller.scrollTop) {
        scroller.scrollTop = Math.max(0, y);
      } else if (y + h > scroller.scrollTop + scroller.clientHeight) {
        scroller.scrollTop = Math.min(maxScroll, y + h - scroller.clientHeight);
      }
    }

    const drawn = drawnRows(marker, latest.current.parts, 1, itemSelector);
    const existing = drawn.find(
      (d) => d.section === next.section && d.index === next.index,
    );
    if (existing) {
      const el = existing.element as HTMLElement;
      syncRoving();
      el.focus({ preventScroll: windowed });
      if (windowed) scrollElementIntoScroller(scroller, el);
      else el.scrollIntoView?.({ block: "nearest" });
      if (windowed) setFocused(targetKey);
      return;
    }

    // Target is not mounted yet in a windowed list: pin and flush synchronously
    // so DOM focus moves immediately without dropping to document.body.
    pendingFocus.current = {
      key: targetKey,
      section: next.section,
      index: next.index,
    };
    flushSync(() => setFocused(targetKey));
  };

  const setStart = useCallback((element: HTMLElement | null) => {
    if (element) start.current = element;
  }, []);

  return { windowed, parts, start: setStart, onFocus, onKeyDown, total };
}
