// The footer's sense of where the reader is: page numbers, chapter and book
// remaining reading time and page estimates, and the chapter marks on the slider.
import type { Location } from "foliate-js/view.js";
import type { SectionExtent } from "../api/bindings";

/** Typical silent reading speed for prose estimates. */
export const WORDS_PER_MINUTE = 250;
/** Matches `WORDS_PER_PAGE` in `crates/epub/src/extent.rs`. */
export const WORDS_PER_PAGE = 300;
/** Reading time credited to an image-only / fixed-layout section (30 s). */
export const IMAGE_PAGE_MINUTES = 0.5;

/** "4 min", "1 h 20 min". */
export function duration(minutes: number): string {
  const rounded = Math.round(minutes);
  if (rounded < 1) return "less than a minute";
  if (rounded < 60) return `${rounded} min`;
  const hours = Math.floor(rounded / 60);
  const rest = rounded % 60;
  return rest ? `${hours} h ${rest} min` : `${hours} h`;
}

/** Compact page count label: "1 page", "12 pages". */
export function pageCount(pages: number): string {
  const rounded = Math.max(1, Math.round(pages));
  return rounded === 1 ? "1 page" : `${rounded} pages`;
}

export interface BookExtentContext {
  sections: SectionExtent[];
  /** Sorted, unique spine indices where top-level chapters begin. */
  chapterStarts?: number[];
  /** Start fraction of each spine section along the whole book (`0..1`). */
  sectionFractions?: number[];
  /** Optional direct fraction within the current section (`0..1`) from the renderer. */
  sectionFraction?: number;
  /** Current spine section href if known (preferred over raw index when matching). */
  currentHref?: string;
}

export interface Whereabouts {
  /** The print edition's page, when the book lists them. */
  page: string | null;
  /** Time and/or pages left in the current chapter. */
  chapterLeft: string | null;
  /** Remaining pages in the current chapter, when measurable. */
  chapterPages: string | null;
  /** Time left in the whole book. */
  bookLeft: string | null;
  /** Remaining pages in the whole book, when measurable. */
  bookPages: string | null;
}

function clamp01(n: number): number {
  if (!Number.isFinite(n)) return 0;
  return Math.min(Math.max(n, 0), 1);
}

/** Resolves progress (`0..1`) inside the current spine section. */
function resolveSectionFraction(
  location: Location,
  sectionIndex: number,
  extent: BookExtentContext,
): number {
  if (
    typeof extent.sectionFraction === "number" &&
    Number.isFinite(extent.sectionFraction)
  ) {
    return clamp01(extent.sectionFraction);
  }
  const fractions = extent.sectionFractions;
  if (fractions && sectionIndex >= 0 && sectionIndex < fractions.length) {
    const start = fractions[sectionIndex] ?? 0;
    const end = fractions[sectionIndex + 1] ?? 1;
    const span = end - start;
    if (span > 1e-6) {
      return clamp01((location.fraction - start) / span);
    }
  }
  return 0;
}

function estimateFromSections(
  location: Location,
  extent: BookExtentContext,
): Omit<Whereabouts, "page"> | null {
  const { sections } = extent;
  if (!sections.length) return null;

  // Prefer the exact spine index when its href agrees, so duplicate spine
  // hrefs never snap back to the first occurrence.
  const rawIndex = location.section?.current;
  let idx = -1;
  if (
    typeof rawIndex === "number" &&
    rawIndex >= 0 &&
    rawIndex < sections.length &&
    (!extent.currentHref || sections[rawIndex].href === extent.currentHref)
  ) {
    idx = rawIndex;
  } else if (extent.currentHref) {
    idx = sections.findIndex((s) => s.href === extent.currentHref);
  }
  if (
    idx < 0 &&
    typeof rawIndex === "number" &&
    rawIndex >= 0 &&
    rawIndex < sections.length
  ) {
    idx = rawIndex;
  }
  if (idx < 0) return null;

  const current = sections[idx];
  const inSection = resolveSectionFraction(location, idx, extent);
  const remainingShare = 1 - inSection;

  // Determine the exclusive end section index of the current chapter.
  const starts = [...new Set(extent.chapterStarts ?? [])]
    .filter((n) => n >= 0 && n < sections.length)
    .sort((a, b) => a - b);
  const nextChapter = starts.find((s) => s > idx);
  const chapterEnd =
    nextChapter !== undefined
      ? nextChapter
      : starts.length > 0 && idx >= starts[starts.length - 1]
        ? sections.length
        : idx + 1;

  // Remaining words & image pages in the current chapter.
  let chapterWords = current.words * remainingShare;
  let chapterImagePages = current.is_image_page && inSection < 0.9 ? 1 : 0;
  let chapterHasContent = current.words > 0 || current.is_image_page;

  for (let i = idx + 1; i < chapterEnd; i++) {
    const sec = sections[i];
    if (!sec.linear) continue;
    chapterWords += sec.words;
    if (sec.is_image_page) chapterImagePages += 1;
    if (sec.words > 0 || sec.is_image_page) chapterHasContent = true;
  }

  // Remaining words & image pages in the whole book (linear spine sections).
  let bookWords = current.linear ? current.words * remainingShare : 0;
  let bookImagePages =
    current.linear && current.is_image_page && inSection < 0.9 ? 1 : 0;
  const bookHasContent = sections.some(
    (s) => s.linear && (s.words > 0 || s.is_image_page),
  );

  for (let i = idx + 1; i < sections.length; i++) {
    const sec = sections[i];
    if (!sec.linear) continue;
    bookWords += sec.words;
    if (sec.is_image_page) bookImagePages += 1;
  }

  if (!bookHasContent && !chapterHasContent) return null;

  const chapterMinutes =
    chapterWords / WORDS_PER_MINUTE + chapterImagePages * IMAGE_PAGE_MINUTES;
  const bookMinutes =
    bookWords / WORDS_PER_MINUTE + bookImagePages * IMAGE_PAGE_MINUTES;

  const chapterEstimatedPages =
    chapterWords / WORDS_PER_PAGE + chapterImagePages;
  const bookEstimatedPages = bookWords / WORDS_PER_PAGE + bookImagePages;

  let chapterLeft: string | null = null;
  let chapterPages: string | null = null;
  if (chapterHasContent) {
    if (chapterWords < 1 && chapterImagePages === 0) {
      chapterLeft = "End of chapter";
    } else {
      chapterLeft =
        chapterMinutes < 1
          ? "less than a minute left in chapter"
          : `~${duration(chapterMinutes)} left in chapter`;
      chapterPages = `${pageCount(chapterEstimatedPages)} left in chapter`;
    }
  }

  let bookLeft: string | null = null;
  let bookPages: string | null = null;
  if (bookHasContent) {
    if (bookWords < 1 && bookImagePages === 0) {
      bookLeft = "End of book";
    } else {
      bookLeft =
        bookMinutes < 1
          ? "less than a minute left in book"
          : `~${duration(bookMinutes)} left in book`;
      bookPages = `${pageCount(bookEstimatedPages)} left in book`;
    }
  }

  return { chapterLeft, chapterPages, bookLeft, bookPages };
}

export function whereabouts(
  location: Location,
  extent?: BookExtentContext,
): Whereabouts {
  const label = location.pageItem?.label?.trim();
  const page = label ? `p. ${label}` : null;

  if (extent?.sections.length) {
    const measured = estimateFromSections(location, extent);
    if (measured) return { page, ...measured };
  }

  const { time } = location;
  const finite = (n: number | undefined): n is number =>
    typeof n === "number" && Number.isFinite(n);
  return {
    page,
    chapterLeft: finite(time?.section)
      ? `${duration(time.section)} left in chapter`
      : null,
    chapterPages: null,
    bookLeft: finite(time?.total)
      ? `About ${duration(time.total)} left in the book`
      : null,
    bookPages: null,
  };
}

/**
 * Where chapters start along the slider, as fractions. `starts` is each
 * chapter's section index; `fractions` is where each section starts. Marks
 * too close to show apart, and the two ends, are left out.
 */
export function chapterMarks(starts: number[], fractions: number[]): number[] {
  const marks: number[] = [];
  for (const index of [...new Set(starts)].sort((a, b) => a - b)) {
    const at = fractions[index];
    if (at === undefined || at <= 0.005 || at >= 0.995) continue;
    if (marks.length && at - marks[marks.length - 1] < 0.01) continue;
    marks.push(at);
  }
  return marks;
}
