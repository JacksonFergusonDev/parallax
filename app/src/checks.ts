// Labels and grouping for "Check library" findings.
import type { CheckKind, Finding, RepairCounts } from "./api/bindings";
import type { Book } from "./api/library";

export interface CheckInfo {
  label: string;
  /** What it means and how to fix it. */
  help: string;
  /** Notes are informational; problems are worth fixing. */
  note?: boolean;
}

export const CHECKS: Record<CheckKind, CheckInfo> = {
  unreadable: {
    label: "Can't be read",
    help: "The file is damaged. Re-import it from another copy.",
  },
  drm: {
    label: "Protected by DRM",
    help: "These won't open on a Kobo when sent as files.",
  },
  missing_files: {
    label: "Files missing from the book",
    help: "The book lists files it doesn't contain; some pages or images may be blank.",
  },
  broken_links: {
    label: "Broken links or images",
    help: "Links or pictures point at files that aren't in the book.",
  },
  no_cover: {
    label: "No cover",
    help: "These books have no cover picture.",
  },
  small_cover: {
    label: "Low-resolution cover",
    help: "Shorter than 1200 pixels, so it looks soft on a Kobo.",
  },
  no_author: {
    label: "No author",
    help: "Select the book to add one.",
  },
  series_without_number: {
    label: "Series without a number",
    help: "Select the book to add its number, or use “Find metadata…”.",
  },
  series_gap: {
    label: "Gaps in series",
    help: "Your library skips a number in these series.",
    note: true,
  },
  unmanifested: {
    label: "Extra files inside the book",
    help: "Files the book doesn't list. Harmless, but they take space.",
    note: true,
  },
  clutter: {
    label: "Mac or Windows clutter",
    help: "Files like .DS_Store. Left out automatically when books are sent.",
    note: true,
  },
  damaged_pages: {
    label: "Damaged pages",
    help: "Pages in these comics aren't readable images. Re-import them from another copy.",
  },
  embedded_fonts: {
    label: "Embedded fonts",
    help: "Not a problem: the Kobo can use the publisher's fonts.",
    note: true,
  },
};

const ORDER = Object.keys(CHECKS) as CheckKind[];

export interface CheckGroup {
  kind: CheckKind;
  info: CheckInfo;
  findings: Finding[];
}

/** Problems first, then notes, each in a fixed order. */
export function groupFindings(findings: Finding[]): CheckGroup[] {
  const groups = new Map<CheckKind, Finding[]>();
  for (const f of findings)
    groups.set(f.check, [...(groups.get(f.check) ?? []), f]);
  return [...groups.entries()]
    .map(([kind, list]) => ({ kind, info: CHECKS[kind], findings: list }))
    .sort(
      (a, b) =>
        Number(!!a.info.note) - Number(!!b.info.note) ||
        ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind),
    );
}

/** The checks Parallax can fix, each a card at the top of Check library. */
export const FIXES = [
  {
    key: "links",
    label: "Broken links and images",
    checks: ["broken_links"],
    help: "Links and pictures that point at files the book doesn't have. Your original files stay as they are: the repairs are made whenever a book is read, sent or exported.",
  },
  {
    key: "covers",
    label: "Covers to improve",
    checks: ["no_cover", "small_cover"],
    help: "Books with no cover, or one shorter than 1200 pixels, which looks soft on a Kobo. You'll choose between what's found online and an upscaled version.",
  },
  {
    key: "authors",
    label: "No author",
    checks: ["no_author"],
    help: "Parallax looks online, at the rest of the series and at the file name. Check the names before you save them.",
  },
] as const satisfies {
  key: string;
  label: string;
  checks: CheckKind[];
  help: string;
}[];

export type FixKey = (typeof FIXES)[number]["key"];

export const findingsFor = (key: FixKey, findings: Finding[]) => {
  const checks: readonly CheckKind[] = FIXES.find((f) => f.key === key)!.checks;
  return findings.filter((f) => checks.includes(f.check));
};

/** Everything the cards don't cover. */
export const otherFindings = (findings: Finding[]) =>
  findings.filter(
    (f) =>
      !FIXES.some((fix) =>
        (fix.checks as readonly CheckKind[]).includes(f.check),
      ),
  );

/** How many books `findings` are about. */
export const bookCount = (findings: Finding[]) =>
  new Set(findings.flatMap((f) => f.book_ids)).size;

export const canRepair = (repairs: RepairCounts | undefined) =>
  !!repairs && repairs.covers + repairs.paths + repairs.unlinked > 0;

const count = (n: number, one: string, many: string) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** What's wrong with a book's links, and what repairing it does. */
export function describeRepairs(repairs: RepairCounts): string {
  return [
    repairs.covers && "The cover page will show the book's cover again",
    repairs.paths &&
      `${count(repairs.paths, "link or picture", "links or pictures")} will point to the right place`,
    repairs.unlinked &&
      `${count(repairs.unlinked, "link", "links")} to missing pages will become plain text`,
    repairs.remaining &&
      `${count(repairs.remaining, "picture isn't", "pictures aren't")} in the book and can't be brought back`,
  ]
    .filter(Boolean)
    .join(". ");
}

/** Books with no author that share an answer: a series, or one book. */
export function authorGroups(books: Book[]) {
  const groups = new Map<string, { name: string; books: Book[] }>();
  for (const book of books) {
    const key = book.series
      ? `series:${book.series.toLowerCase()}`
      : `book:${book.id}`;
    const group = groups.get(key) ?? { name: book.series ?? "", books: [] };
    group.books.push(book);
    groups.set(key, group);
  }
  return [...groups].map(([key, group]) => ({
    key,
    name: group.books.length === 1 ? group.books[0].title : group.name,
    books: group.books,
  }));
}

/** Whether what's typed is these names, however it's spaced. */
export const sameNames = (typed: string, names: string[]) =>
  typed
    .split(",")
    .map((n) => n.trim())
    .filter(Boolean)
    .join("|") === names.join("|");
