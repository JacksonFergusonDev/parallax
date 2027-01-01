// Keyboard-accessible passage highlighting for the EPUB reader.
// Lets users select visible passages by sentence or word with arrow keys and
// Shift+Arrow, pick a highlight colour, add a note, or define a word, saving
// through the exact same CFI/storage pipeline as pointer highlights.
import type { HighlightColor } from "../api/bindings";
import { isDefinableSelection } from "./dictionary";
import { COLOR_NAMES, COLORS, boxInWindow, shortened } from "./highlights";

export type Granularity = "sentence" | "word";

export interface TextUnit {
  startNode: Text;
  startOffset: number;
  endNode: Text;
  endOffset: number;
  text: string;
}

const BLOCK_TAGS = new Set([
  "ADDRESS",
  "ARTICLE",
  "ASIDE",
  "BLOCKQUOTE",
  "DD",
  "DIV",
  "DL",
  "DT",
  "FIGCAPTION",
  "FIGURE",
  "FOOTER",
  "H1",
  "H2",
  "H3",
  "H4",
  "H5",
  "H6",
  "HEADER",
  "LI",
  "MAIN",
  "NAV",
  "OL",
  "P",
  "PRE",
  "SECTION",
  "TD",
  "TH",
  "TR",
  "UL",
]);

function blockContainer(node: Node, root: Element): Element {
  let cur: Element | null = node.parentElement;
  while (cur && cur !== root) {
    if (BLOCK_TAGS.has(cur.tagName.toUpperCase())) return cur;
    cur = cur.parentElement;
  }
  return root;
}

function isSkippedElement(el: Element | null): boolean {
  if (!el) return true;
  if (el.closest("script, style, noscript, [hidden], [aria-hidden='true']")) {
    return true;
  }
  return false;
}

interface TextSpan {
  node: Text;
  start: number;
  end: number;
}

interface RectLike {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

function makeSegmenter(
  lang: string,
  granularity: Granularity,
): Intl.Segmenter | null {
  if (typeof Intl === "undefined" || !("Segmenter" in Intl)) return null;
  try {
    return new Intl.Segmenter(lang || "en", { granularity });
  } catch {
    return new Intl.Segmenter("en", { granularity });
  }
}

function segmentString(
  text: string,
  granularity: Granularity,
  lang: string,
): { index: number; length: number; segment: string }[] {
  const segmenter = makeSegmenter(lang, granularity);
  if (segmenter) {
    const out: { index: number; length: number; segment: string }[] = [];
    for (const part of segmenter.segment(text)) {
      if (granularity === "word" && !part.isWordLike) continue;
      if (!part.segment.trim()) continue;
      out.push({
        index: part.index,
        length: part.segment.length,
        segment: part.segment,
      });
    }
    return out;
  }

  // Fallback for environments without Intl.Segmenter.
  const regex =
    granularity === "word"
      ? /[\p{L}\p{N}’'-]+/gu
      : /[^.!?]+[.!?]+(?=\s|$)|[^.!?]+$/gu;
  const out: { index: number; length: number; segment: string }[] = [];
  for (const match of text.matchAll(regex)) {
    const seg = match[0];
    if (!seg.trim() || match.index === undefined) continue;
    out.push({ index: match.index, length: seg.length, segment: seg });
  }
  return out;
}

function rectsIntersect(a: RectLike, b: RectLike): boolean {
  if (a.width <= 0 && a.height <= 0) return false;
  return (
    a.right > b.left && a.left < b.right && a.bottom > b.top && a.top < b.bottom
  );
}

/** Resolves the visible reader viewport in host-window coordinates. */
function visibleViewport(customViewport?: RectLike): RectLike | null {
  if (customViewport && customViewport.width > 0 && customViewport.height > 0) {
    return customViewport;
  }
  const book = document.getElementById("book");
  const bookRect = book?.getBoundingClientRect?.();
  if (bookRect && bookRect.width > 0 && bookRect.height > 0) {
    return bookRect;
  }
  if (window.innerWidth > 0 && window.innerHeight > 0) {
    return {
      left: 0,
      top: 0,
      right: window.innerWidth,
      bottom: window.innerHeight,
      width: window.innerWidth,
      height: window.innerHeight,
    };
  }
  return null;
}

/** Projects a range inside a chapter iframe into host-window coordinates. */
function rangeRectsInWindow(
  range: Range,
  frameOffset: { left: number; top: number },
): RectLike[] {
  const list = range.getClientRects?.();
  const raw: RectLike[] =
    list && list.length > 0
      ? [...list]
      : range.getBoundingClientRect
        ? [range.getBoundingClientRect()]
        : [];
  return raw
    .filter((r) => r.width > 0 || r.height > 0)
    .map((r) => ({
      left: r.left + frameOffset.left,
      top: r.top + frameOffset.top,
      right: r.right + frameOffset.left,
      bottom: r.bottom + frameOffset.top,
      width: r.width,
      height: r.height,
    }));
}

/** Collects selectable sentence or word units from `doc`, scoped to the
 * visible page viewport in host-window coordinates (projecting through
 * `frameElement`, since foliate expands chapter iframes to the whole chapter).
 * Falls back to all units in layout-free test environments like jsdom. */
export function collectUnits(
  doc: Document,
  granularity: Granularity,
  viewportOverride?: RectLike,
): TextUnit[] {
  const body = doc.body;
  if (!body) return [];

  const lang = doc.documentElement?.lang?.trim() || "en";

  // Walk both text nodes and elements so `<br>` acts as a segment boundary.
  const walker = doc.createTreeWalker(
    body,
    NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT,
  );
  const groups: Text[][] = [];
  let lastBlock: Element | null = null;
  let forceBreak = false;

  let node = walker.nextNode();
  while (node) {
    if (node.nodeType === Node.ELEMENT_NODE) {
      const el = node as Element;
      if (el.tagName.toUpperCase() === "BR") {
        forceBreak = true;
      }
    } else if (node.nodeType === Node.TEXT_NODE) {
      const textNode = node as Text;
      if (
        textNode.data.trim().length > 0 &&
        !isSkippedElement(textNode.parentElement)
      ) {
        const block = blockContainer(textNode, body);
        if (forceBreak || block !== lastBlock || !groups.length) {
          groups.push([textNode]);
          lastBlock = block;
          forceBreak = false;
        } else {
          groups[groups.length - 1].push(textNode);
        }
      }
    }
    node = walker.nextNode();
  }
  if (!groups.length) return [];

  const allUnits: TextUnit[] = [];
  for (const group of groups) {
    let combined = "";
    const spans: TextSpan[] = [];
    for (const textNode of group) {
      const start = combined.length;
      combined += textNode.data;
      spans.push({ node: textNode, start, end: combined.length });
    }

    const resolveOffset = (
      charPos: number,
      preferEnd: boolean,
    ): { node: Text; offset: number } | null => {
      for (const span of spans) {
        if (preferEnd ? charPos <= span.end : charPos < span.end) {
          return {
            node: span.node,
            offset: Math.max(
              0,
              Math.min(charPos - span.start, span.node.data.length),
            ),
          };
        }
      }
      const last = spans[spans.length - 1];
      return last ? { node: last.node, offset: last.node.data.length } : null;
    };

    for (const seg of segmentString(combined, granularity, lang)) {
      const trimmedStart =
        seg.index + (seg.segment.length - seg.segment.trimStart().length);
      const trimmedEnd =
        seg.index +
        seg.length -
        (seg.segment.length - seg.segment.trimEnd().length);
      if (trimmedEnd <= trimmedStart) continue;
      const startPos = resolveOffset(trimmedStart, false);
      const endPos = resolveOffset(trimmedEnd, true);
      if (!startPos || !endPos) continue;
      allUnits.push({
        startNode: startPos.node,
        startOffset: startPos.offset,
        endNode: endPos.node,
        endOffset: endPos.offset,
        text: combined
          .slice(trimmedStart, trimmedEnd)
          .replace(/\s+/g, " ")
          .trim(),
      });
    }
  }

  if (!allUnits.length) return [];

  // Filter individual units against the visible reader viewport so paragraphs
  // split across a paginated column break only offer visible units.
  const viewport = visibleViewport(viewportOverride);
  if (!viewport) return allUnits;

  const frame = doc.defaultView?.frameElement;
  const frameRect = frame?.getBoundingClientRect?.();
  const frameOffset = frameRect
    ? { left: frameRect.left, top: frameRect.top }
    : { left: 0, top: 0 };

  const visible: TextUnit[] = [];
  let anyMeasured = false;
  for (const unit of allUnits) {
    const range = doc.createRange();
    range.setStart(unit.startNode, unit.startOffset);
    range.setEnd(unit.endNode, unit.endOffset);
    const rects = rangeRectsInWindow(range, frameOffset);
    if (rects.length > 0) anyMeasured = true;
    if (rects.some((r) => rectsIntersect(r, viewport))) {
      visible.push(unit);
    }
  }
  return anyMeasured && visible.length ? visible : allUnits;
}

/** Builds a live DOM `Range` covering `units[min(anchor, focus)..=max(anchor, focus)]`. */
export function rangeForSelection(
  doc: Document,
  units: TextUnit[],
  anchor: number,
  focus: number,
): Range | null {
  if (!units.length) return null;
  const lo = Math.max(0, Math.min(anchor, focus, units.length - 1));
  const hi = Math.max(0, Math.min(Math.max(anchor, focus), units.length - 1));
  const range = doc.createRange();
  range.setStart(units[lo].startNode, units[lo].startOffset);
  range.setEnd(units[hi].endNode, units[hi].endOffset);
  return range;
}

const element = <T extends HTMLElement>(id: string) =>
  document.getElementById(id) as T;

export interface KeyboardHighlightOptions {
  /** Returns the active book page document and section index. */
  getPage: () => { doc: Document; index: number } | null;
  /** Saves a highlight through the exact same pipeline as pointer selection. */
  onSave: (
    range: Range,
    section: number,
    color: HighlightColor,
  ) => Promise<void>;
  /** Saves a highlight and opens the note editor on it. */
  onSaveWithNote: (
    range: Range,
    section: number,
    color: HighlightColor,
  ) => Promise<void>;
  /** Opens the dictionary popover for the current selection. */
  onDefine: (
    text: string,
    near: ReturnType<typeof boxInWindow>,
    opener: HTMLElement | null,
  ) => void;
  /** Announces polite screen-reader status messages. */
  announce: (message: string) => void;
  /** Restores focus when exiting highlight mode. */
  onExitFocus: () => void;
  /** Reports save errors cleanly to the user. */
  onError?: (error: unknown) => void;
}

export function setUpKeyboardHighlight(options: KeyboardHighlightOptions) {
  const bar = element("kb-highlight");
  const preview = element("kb-highlight-preview");
  const unitBtn = element<HTMLButtonElement>("kb-highlight-unit");
  const defineBtn = element<HTMLButtonElement>("kb-highlight-define");
  const noteBtn = element<HTMLButtonElement>("kb-highlight-note");
  const saveBtn = element<HTMLButtonElement>("kb-highlight-save");
  const cancelBtn = element<HTMLButtonElement>("kb-highlight-cancel");
  const swatches = [
    ...bar.querySelectorAll<HTMLButtonElement>("[data-kb-color]"),
  ];

  let active = false;
  let pageDoc: Document | null = null;
  let sectionIndex = 0;
  let granularity: Granularity = "sentence";
  let units: TextUnit[] = [];
  let anchor = 0;
  let focus = 0;
  let color: HighlightColor = "yellow";
  let opener: HTMLElement | null = null;
  let announceTimer: number | null = null;

  const announceLater = (msg: string, immediate = false) => {
    if (announceTimer !== null) {
      window.clearTimeout(announceTimer);
      announceTimer = null;
    }
    if (immediate) {
      options.announce(msg);
      return;
    }
    announceTimer = window.setTimeout(() => {
      announceTimer = null;
      options.announce(msg);
    }, 120);
  };

  const currentRange = (): Range | null => {
    if (!pageDoc || !units.length) return null;
    return rangeForSelection(pageDoc, units, anchor, focus);
  };

  const syncSwatches = () => {
    for (const btn of swatches) {
      btn.setAttribute("aria-pressed", String(btn.dataset.kbColor === color));
    }
  };

  const syncSelection = (announceText: boolean) => {
    const range = currentRange();
    if (!range || !pageDoc) return;
    const sel = pageDoc.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(range);
    const selectedText = range.toString().replace(/\s+/g, " ").trim();
    preview.textContent = shortened(selectedText, 120);
    unitBtn.textContent = granularity === "sentence" ? "Sentence" : "Word";
    unitBtn.setAttribute(
      "aria-label",
      `Selection unit: ${granularity}. Press S to switch.`,
    );
    defineBtn.hidden = !isDefinableSelection(selectedText);
    syncSwatches();
    if (announceText) {
      announceLater(shortened(selectedText, 160));
    }
  };

  const clearSelection = () => {
    pageDoc?.getSelection()?.removeAllRanges();
  };

  const exit = (restoreFocus: boolean, announceCancel = false) => {
    if (!active) return;
    active = false;
    if (announceTimer !== null) {
      window.clearTimeout(announceTimer);
      announceTimer = null;
    }
    bar.hidden = true;
    clearSelection();
    pageDoc = null;
    units = [];
    const back = opener;
    opener = null;
    if (announceCancel) options.announce("Highlight cancelled.");
    if (restoreFocus) {
      if (
        back &&
        back.isConnected &&
        !back.closest("[hidden]") &&
        back !== document.body &&
        back !== document.documentElement &&
        back.id !== "book"
      ) {
        back.focus();
      } else {
        options.onExitFocus();
      }
    }
  };

  const setColor = (next: HighlightColor) => {
    color = next;
    syncSwatches();
    announceLater(`Colour: ${COLOR_NAMES[next]}.`, true);
  };

  const toggleGranularity = () => {
    if (!pageDoc) return;
    const before = currentRange();
    granularity = granularity === "sentence" ? "word" : "sentence";
    units = collectUnits(pageDoc, granularity);
    if (!units.length) {
      exit(true, true);
      return;
    }
    // Keep cursor on the unit enclosing the start of the previous selection.
    let best = 0;
    if (before) {
      const point = pageDoc.createRange();
      point.setStart(before.startContainer, before.startOffset);
      point.collapse(true);
      let firstAfter: number | null = null;
      for (let i = 0; i < units.length; i++) {
        const probe = pageDoc.createRange();
        probe.setStart(units[i].startNode, units[i].startOffset);
        probe.setEnd(units[i].endNode, units[i].endOffset);
        const startsBeforeOrAt =
          probe.compareBoundaryPoints(Range.START_TO_START, point) <= 0;
        const endsAfter =
          probe.compareBoundaryPoints(Range.END_TO_END, point) > 0;
        if (startsBeforeOrAt && endsAfter) {
          best = i;
          firstAfter = null;
          break;
        }
        if (endsAfter && firstAfter === null) {
          firstAfter = i;
        }
      }
      if (firstAfter !== null) best = firstAfter;
    }
    anchor = best;
    focus = best;
    syncSelection(false);
    const range = currentRange();
    const snippet = range ? shortened(range.toString(), 120) : "";
    announceLater(
      `${granularity === "sentence" ? "Sentence" : "Word"} selection. ${snippet}`,
      true,
    );
  };

  const move = (delta: number, extend: boolean) => {
    if (!units.length) return;
    const next = Math.max(0, Math.min(units.length - 1, focus + delta));
    if (extend) {
      focus = next;
    } else {
      anchor = next;
      focus = next;
    }
    syncSelection(true);
  };

  const commit = async (withNote: boolean) => {
    const range = currentRange();
    if (!range) {
      exit(true);
      return;
    }
    const savedSection = sectionIndex;
    const savedColor = color;
    const cloned = range.cloneRange();
    // Close keyboard highlight bar first; note mode will open the marker form.
    exit(!withNote, false);
    try {
      if (withNote) {
        await options.onSaveWithNote(cloned, savedSection, savedColor);
      } else {
        await options.onSave(cloned, savedSection, savedColor);
        options.announce("Highlight saved.");
      }
    } catch (error) {
      options.announce("That highlight could not be saved.");
      options.onError?.(error);
      options.onExitFocus();
    }
  };

  const defineCurrent = () => {
    const range = currentRange();
    if (!range) return;
    const text = range.toString().replace(/\s+/g, " ").trim();
    if (!isDefinableSelection(text)) return;
    options.onDefine(text, boxInWindow(range), defineBtn);
  };

  const start = (from?: HTMLElement | null) => {
    const page = options.getPage();
    if (!page) {
      options.announce("No text available to highlight on this page.");
      return false;
    }
    const found = collectUnits(page.doc, granularity);
    if (!found.length) {
      options.announce("No text available to highlight on this page.");
      return false;
    }
    active = true;
    pageDoc = page.doc;
    sectionIndex = page.index;
    units = found;
    anchor = 0;
    focus = 0;
    opener = from ?? (document.activeElement as HTMLElement | null);
    bar.hidden = false;
    syncSelection(false);
    bar.tabIndex = -1;
    bar.focus({ preventScroll: true });
    const firstText = shortened(units[0].text, 120);
    announceLater(
      `Highlight mode, ${granularity} selection. Use arrow keys to move, Shift with arrows to extend, Enter to save, Escape to cancel. Selected: ${firstText}`,
      true,
    );
    return true;
  };

  for (const btn of swatches) {
    btn.addEventListener("click", () => {
      setColor(btn.dataset.kbColor as HighlightColor);
    });
  }
  unitBtn.addEventListener("click", toggleGranularity);
  defineBtn.addEventListener("click", defineCurrent);
  noteBtn.addEventListener("click", () => void commit(true));
  saveBtn.addEventListener("click", () => void commit(false));
  cancelBtn.addEventListener("click", () => exit(true, true));

  /** Handles keys while keyboard highlight mode is active. Returns true if consumed. */
  const handleKey = (event: KeyboardEvent): boolean => {
    if (!active) return false;
    if (event.isComposing || event.keyCode === 229) return false;
    if (event.metaKey || event.ctrlKey || event.altKey) return false;

    const target = event.target as HTMLElement | null;
    const onControl = !!target?.closest?.("button, input, textarea, select");

    switch (event.key) {
      case "Escape":
        event.preventDefault();
        exit(true, true);
        return true;
      case "ArrowRight":
      case "ArrowDown":
        event.preventDefault();
        move(1, event.shiftKey);
        return true;
      case "ArrowLeft":
      case "ArrowUp":
        event.preventDefault();
        move(-1, event.shiftKey);
        return true;
      case "PageDown":
      case "PageUp":
        // Never turn pages while keyboard highlight mode is active.
        event.preventDefault();
        return true;
      case " ":
        if (onControl) return false;
        event.preventDefault();
        return true;
      case "Enter":
        if (onControl) return false;
        event.preventDefault();
        void commit(false);
        return true;
      case "s":
      case "S":
        event.preventDefault();
        toggleGranularity();
        return true;
      case "n":
      case "N":
        event.preventDefault();
        void commit(true);
        return true;
      case "d":
      case "D":
        if (!defineBtn.hidden) {
          event.preventDefault();
          defineCurrent();
          return true;
        }
        return false;
      case "1":
      case "2":
      case "3":
      case "4": {
        const idx = Number(event.key) - 1;
        if (COLORS[idx]) {
          event.preventDefault();
          setColor(COLORS[idx]);
          return true;
        }
        return false;
      }
      default:
        return false;
    }
  };

  return {
    start,
    cancel: () => exit(true, true),
    close: () => exit(false, false),
    isOpen: () => active,
    handleKey,
  };
}
