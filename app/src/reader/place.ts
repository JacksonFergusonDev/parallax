// Opening a book at a given place: finding it on the page, hearing about later
// requests for this window, and holding the saved reading place until the
// reader moves on.
import type { ReaderPlace } from "./backend";

let latest: ReaderPlace | null = null;
let listener: ((place: ReaderPlace) => void) | null = null;

// Listening from the start, so a request that arrives while the book is still
// opening waits for the reader instead of being lost.
window.addEventListener("parallax-place", (event) => {
  latest = (event as CustomEvent<ReaderPlace>).detail;
  deliver();
});

function deliver() {
  if (!latest || !listener) return;
  const place = latest;
  latest = null;
  listener(place);
}

/** Calls `handler` with each place the app asks this window to show. */
export function onPlace(handler: (place: ReaderPlace) => void) {
  listener = handler;
  deliver();
}

/**
 * Keeps the saved reading place as it is after arriving somewhere else, until
 * the reader moves on by their own hand. `onRelease` runs when they do.
 */
export function placeHold(onRelease: () => void = () => {}) {
  let held = false;
  return {
    hold() {
      held = true;
    },
    held: () => held,
    /** Returns whether it was holding. */
    release() {
      if (!held) return false;
      held = false;
      onRelease();
      return true;
    },
  };
}

const SKIPPED = new Set(["script", "style", "rt", "rp"]);

/** A character as it is compared: no accents, case or spacing. */
function fold(char: string) {
  return char
    .normalize("NFKD")
    .replace(/[\p{M}\p{Cf}\s]/gu, "")
    .toLowerCase();
}

/**
 * The first run of text in `doc` that reads as `quote`, across elements, and
 * ignoring accents, case and spacing, which differ between the book's markup
 * and the text a search stored.
 */
export function findQuote(doc: Document, quote: string): Range | null {
  const wanted = Array.from(quote, fold).join("");
  if (!wanted) return null;
  const root = doc.body ?? doc.documentElement;
  const walker = doc.createTreeWalker(root, 0x4 /* NodeFilter.SHOW_TEXT */);
  let text = "";
  /** Where each character of `text` came from. */
  const spots: { node: Node; start: number; end: number }[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (SKIPPED.has(node.parentElement?.localName.toLowerCase() ?? ""))
      continue;
    let offset = 0;
    for (const char of node.nodeValue ?? "") {
      const end = offset + char.length;
      for (const unit of fold(char)) {
        for (let i = 0; i < unit.length; i++)
          spots.push({ node, start: offset, end });
        text += unit;
      }
      offset = end;
    }
  }
  const at = text.indexOf(wanted);
  if (at < 0) return null;
  const first = spots[at];
  const last = spots[at + wanted.length - 1];
  const range = doc.createRange();
  range.setStart(first.node, first.start);
  range.setEnd(last.node, last.end);
  return range;
}

interface Placeable {
  book: {
    sections: { id: string; createDocument?: () => Promise<Document> }[];
  };
  resolveCFI(cfi: string): {
    index: number;
    anchor?: (doc: Document) => unknown;
  };
  resolveNavigation(target: string): { index: number } | null | undefined;
  getCFI(index: number, range?: Range): string;
}

/** Where to send the view: a CFI, a section number or a fraction of the book. */
export type Target = string | number | { fraction: number };

export async function placeTarget(
  view: Placeable,
  place: ReaderPlace,
): Promise<Target> {
  const { sections } = view.book;
  const documentOf = async (index: number) => {
    try {
      return (await sections[index]?.createDocument?.()) ?? null;
    } catch {
      return null;
    }
  };
  if (place.cfi) {
    try {
      const { index, anchor } = view.resolveCFI(place.cfi);
      const doc = await documentOf(index);
      if (doc && anchor?.(doc)) return place.cfi;
    } catch {
      // Not a place in this copy of the book; try the next way.
    }
  }
  let section = sections.findIndex((s) => s.id === place.href);
  if (section < 0)
    section = view.resolveNavigation(place.href)?.index ?? section;
  if (place.quote && section >= 0) {
    const doc = await documentOf(section);
    const range = doc && findQuote(doc, place.quote);
    if (range) return view.getCFI(section, range);
  }
  if (place.fraction != null) return { fraction: place.fraction };
  return Math.max(section, 0);
}

/** The page a place names in a comic of `count` pages. */
export function comicPlace(place: ReaderPlace, count: number): number | null {
  const match = place.href.match(/^comic-page\/(\d+)$/);
  if (match && Number(match[1]) < count) return Number(match[1]);
  if (place.fraction == null) return null;
  return Math.round(Math.min(Math.max(place.fraction, 0), 1) * (count - 1));
}
