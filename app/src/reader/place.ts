// Opening a book at a given place: finding it on the page, hearing about later
// requests for this window, and holding the saved reading place until the
// reader moves on.
import type { ReaderPlace } from "../api/bindings";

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
/** Elements whose text stands apart from the text around it. */
const BLOCKS = new Set(
  "address article aside blockquote body caption center dd div dl dt figcaption figure footer h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section table tbody td tfoot th thead tr ul".split(
    " ",
  ),
);
/** Scripts written without spaces, where any character can begin a match; as
 * `is_unspaced` in crates/search/src/words.rs has them. */
const UNSPACED =
  /[\u0e00-\u0eff\u1000-\u109f\u1780-\u17ff\u2e80-\u2fff\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uac00-\ud7af\uf900-\ufaff\uff66-\uff9f\u{20000}-\u{3ffff}]/u;

/** What the C1 controls mean in old books, which HTML reads as Windows-1252. */
const WINDOWS_1252 =
  "\u20ac\u0081\u201a\u0192\u201e\u2026\u2020\u2021\u02c6\u2030\u0160\u2039\u0152\u008d\u017d\u008f\u0090\u2018\u2019\u201c\u201d\u2022\u2013\u2014\u02dc\u2122\u0161\u203a\u0153\u009d\u017e\u0178";

/** A character as it is compared: no accents, case or spacing. */
function fold(char: string) {
  return (WINDOWS_1252[char.charCodeAt(0) - 0x80] ?? char)
    .normalize("NFKD")
    .replace(/[\p{M}\p{Cc}\p{Cf}\s]/gu, "")
    .toLowerCase();
}

/** One code unit of the text being searched. */
interface Spot {
  node: Node;
  start: number;
  end: number;
  /** Part of a word written with spaces between words. */
  word: boolean;
  /** Space or a new block comes between it and the one before. */
  apart: boolean;
}

/** Whether a match may begin or end between two characters. */
const between = (before: Spot | undefined, after: Spot | undefined) =>
  !before || !after || after.apart || !before.word || !after.word;

/** The element a text node is in, unless it isn't shown as words. */
function blockOf(node: Node, root: Element): Element | null {
  let block: Element | null = null;
  for (let at = node.parentElement; at; at = at.parentElement) {
    const name = at.localName.toLowerCase();
    if (SKIPPED.has(name)) return null;
    if (!block && BLOCKS.has(name)) block = at;
    if (at === root) break;
  }
  return block ?? root;
}

/** A quote at least this long may begin or end inside a word, as a highlight
 * can. A shorter one would turn up inside other words by chance. */
const MIN_PARTIAL = 12;

/**
 * The run of whole words in `doc` that reads as `quote`, across elements, and
 * ignoring accents, case and spacing, which differ between the book's markup
 * and the text a search stored. Of several, the one nearest `near`, a fraction
 * of the way through the document, else the first. Failing whole words, a long
 * quote is found where it cuts into them.
 */
export function findQuote(
  doc: Document,
  quote: string,
  near?: number,
): Range | null {
  const wanted = Array.from(quote, fold).join("");
  if (!wanted) return null;
  const root = doc.body ?? doc.documentElement;
  const walker = doc.createTreeWalker(
    root,
    0x5 /* NodeFilter.SHOW_ELEMENT | SHOW_TEXT */,
  );
  let text = "";
  /** Where each code unit of `text` came from. */
  const spots: Spot[] = [];
  let block: Element | null = null;
  let apart = false;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.nodeType !== 3) {
      if ((node as Element).localName.toLowerCase() === "br") apart = true;
      continue;
    }
    const within = blockOf(node, root);
    if (!within) continue;
    apart ||= within !== block;
    block = within;
    let offset = 0;
    for (const char of node.nodeValue ?? "") {
      const end = offset + char.length;
      const folded = fold(char);
      if (/\s/u.test(char)) apart = true;
      const word = /[\p{L}\p{N}]/u.test(folded) && !UNSPACED.test(folded);
      for (let i = 0; i < folded.length; i++) {
        spots.push({ node, start: offset, end, word, apart });
        apart = false;
      }
      text += folded;
      offset = end;
    }
  }
  let best: number | null = null;
  let partial: number | null = null;
  const away = (at: number) => Math.abs(at / text.length - (near ?? 0));
  for (let at = text.indexOf(wanted); at >= 0;) {
    const end = at + wanted.length;
    if (
      between(spots[at - 1], spots[at]) &&
      between(spots[end - 1], spots[end])
    ) {
      if (best === null || away(at) < away(best)) best = at;
      if (near === undefined) break;
    } else if (partial === null || away(at) < away(partial)) {
      partial = at;
    }
    at = text.indexOf(wanted, at + 1);
  }
  if (wanted.length >= MIN_PARTIAL) best ??= partial;
  if (best === null) return null;
  const first = spots[best];
  const last = spots[best + wanted.length - 1];
  const range = doc.createRange();
  range.setStart(first.node, first.start);
  range.setEnd(last.node, last.end);
  return range;
}

interface Placeable {
  book: {
    sections: {
      id: string;
      size?: number;
      linear?: string | null;
      createDocument?: () => Promise<Document>;
    }[];
  };
  resolveCFI(cfi: string): {
    index: number;
    anchor?: (doc: Document) => unknown;
  };
  resolveNavigation(target: string): { index: number } | null | undefined;
  getCFI(index: number, range?: Range): string;
}

/** How far through section `index` a fraction of the book falls, with the
 * book measured as the search measured it. */
function withinSection(
  sections: Placeable["book"]["sections"],
  index: number,
  fraction: number | undefined,
) {
  const size = (s: Placeable["book"]["sections"][number]) =>
    s.linear === "no" ? 0 : (s.size ?? 0);
  const total = sections.reduce((sum, s) => sum + size(s), 0);
  const own = size(sections[index]);
  if (fraction == null || !own) return undefined;
  const before = sections.slice(0, index).reduce((sum, s) => sum + size(s), 0);
  return Math.min(Math.max((fraction * total - before) / own, 0), 1);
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
    const range =
      doc &&
      findQuote(
        doc,
        place.quote,
        withinSection(sections, section, place.fraction),
      );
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
