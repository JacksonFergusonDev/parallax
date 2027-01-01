// Browser-only stand-in for the Rust backend, so the UI can be developed and
// screenshotted with `pnpm dev` in a normal browser. Loaded only in dev builds
// when not running inside Tauri; never part of the app bundle.
import { emit } from "@tauri-apps/api/event";
import type { Channel } from "@tauri-apps/api/core";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type {
  BackupPolicy,
  BookId,
  ContentId,
  DeviceBook,
  DeviceImportOutcome,
  DeviceInfo,
  EmailSettings,
  Finding,
  GoodreadsMatch,
  Issue,
  LibraryBook,
  LibraryDuplicateGroup,
  ListedBookSummary,
  ManagedBook,
  Progress,
  Proposal,
  ReaderSettings,
  RepairCounts,
  Rule,
  SettingKey,
  ProposedGenre,
} from "../api/bindings";
import { CATALOGS } from "../catalogs";
import type { Book } from "../api/library";
import type { Answer, Args, Command } from "../api/ipc";
import { DEFAULT_SETTINGS } from "../reader/backend";
import { emptyInsights, goodreadsBook, mockInsights } from "./goodreadsMock";
import { mockHighlights } from "./highlightsMock";
import { mockSearch } from "./mockSearch";
import { syntheticBooks } from "./syntheticLibrary";
import {
  bookId,
  bookIds,
  calibreId,
  contentId,
  deviceAddress,
  devicePath,
  deviceSerial,
  fileHash,
  highlightId,
  ruleId,
} from "./ids";

const PALETTE = [
  "#2f6f5e",
  "#8a3b2e",
  "#2e4a8a",
  "#7a5c1e",
  "#5b2e7a",
  "#1e6a7a",
];

function coverSvg(title: string, author: string, i: number): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="600">
    <rect width="400" height="600" fill="${PALETTE[i % PALETTE.length]}"/>
    <text x="32" y="260" font-family="Georgia" font-size="40" fill="#fff">${title.slice(0, 16)}</text>
    <text x="32" y="320" font-family="Georgia" font-size="22" fill="#fffc">${author}</text></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

const SAMPLE: [string, string, string | null, string | null, string[]][] = [
  [
    "The Lies of Locke Lamora",
    "Scott Lynch",
    "Gentleman Bastard",
    "1",
    ["Fantasy"],
  ],
  [
    "Red Seas Under Red Skies",
    "Scott Lynch",
    "Gentleman Bastard",
    "2",
    ["Fantasy"],
  ],
  ["Dune", "Frank Herbert", "Dune Chronicles", "1", ["Sci-Fi"]],
  ["Paradise Lost", "John Milton", null, null, ["Poetry", "Classics"]],
  ["Pride and Prejudice", "Jane Austen", null, null, ["Classics"]],
  [
    "We Are Legion (We Are Bob)",
    "Dennis E. Taylor",
    "Bobiverse",
    "1",
    ["Sci-Fi"],
  ],
  ["Warbreaker", "Brandon Sanderson", null, null, ["Fantasy"]],
  ["A Book Without a Cover", "Anonymous", null, null, []],
];

let books: LibraryBook[] = SAMPLE.map(
  ([title, author, series, index, tags], i) => ({
    id: bookId(i + 1),
    title,
    authors: [author],
    series,
    series_index: index,
    tags,
    language: "en",
    publisher: i % 2 ? "Penguin" : null,
    published: i % 3 ? `${1965 + i * 4}-08-15T04:00:00+00:00` : null,
    description:
      i === 0
        ? `<p>${"A sweeping tale of politics, prophecy and desert survival. ".repeat(8)}</p><p>Now <i>with</i> a new introduction.</p>`
        : null,
    identifiers: i === 0 ? [{ scheme: "isbn", value: "9780441013593" }] : [],
    words: 60_000 + i * 21_000,
    pages: 200 + i * 70,
    pages_estimated: i % 4 !== 1,
    original_name: `${title}.epub`,
    file_size: 1_000_000,
    format: "epub",
    kind: "book",
    direction: "ltr",
    has_cover: i < SAMPLE.length - 1,
    custom_cover: false,
    cover_upscaled: false,
    repaired: false,
    added_at: "2026-10-31T00:00:00Z",
    modified_at: "2026-10-31T00:00:00Z",
    cover: i < SAMPLE.length - 1 ? coverSvg(title, author, i) : null,
    contributors: i === 5 ? [{ name: "Some Translator", role: "trl" }] : [],
    annotations: i === 2 ? 3 : 0,
    reading:
      i === 2
        ? {
            device_serial: deviceSerial("N000000000001"),
            status: "reading" as const,
            percent: 42,
            last_read: "2026-10-29T20:00:00Z",
            time_spent_secs: 7200,
            seen_at: "2026-10-31T00:00:00Z",
          }
        : i === 4
          ? {
              device_serial: deviceSerial("N000000000001"),
              status: "finished" as const,
              percent: 100,
              last_read: "2026-09-01T20:00:00Z",
              time_spent_secs: 30000,
              seen_at: "2026-10-31T00:00:00Z",
            }
          : null,
  }),
);

// A second copy of Dune, for duplicate review.
books.push({
  ...books.find((b) => b.title === "Dune")!,
  id: bookId(books.length + 1),
  title: "Dune: Deluxe Edition",
  series: null,
  series_index: null,
  tags: [],
  original_name: "Dune Deluxe.epub",
  file_size: 3_400_000,
  added_at: "2026-09-01T00:00:00Z",
  modified_at: "2026-09-01T00:00:00Z",
});

for (const [series, volume, kind] of [
  ["The Glass Harbor", "1", "manga"],
  ["The Glass Harbor", "2", "manga"],
  ["Signal Fires", "1", "comic"],
] as const) {
  const id = books.length + 1;
  const title = `${series} Vol. ${volume}`;
  books.push({
    ...books[0],
    id: bookId(id),
    title,
    series,
    series_index: volume,
    kind,
    format: "cbz",
    direction: kind === "manga" ? "rtl" : "ltr",
    pages: 219,
    pages_estimated: false,
    words: null,
    identifiers: [],
    description: null,
    original_name: `${title}.cbz`,
    cover: coverSvg(title, "Avery Park", id),
    authors: ["Avery Park"],
    contributors: [{ name: "Casey Lin", role: "art" }],
  });
}

// Books that don't say who wrote them, for Check library.
for (const [title, series, volume] of [
  ["The Glass Harbor Vol. 3", "The Glass Harbor", "3"],
  ["The Glass Harbor Vol. 4", "The Glass Harbor", "4"],
  ["Letters from the North", null, null],
] as const) {
  const id = books.length + 1;
  books.push({
    ...books.find((b) => b.series === "The Glass Harbor")!,
    id: bookId(id),
    title,
    series,
    series_index: volume,
    ...(!series && { kind: "book", format: "epub", direction: "ltr" }),
    original_name: `${title}.${series ? "cbz" : "epub"}`,
    cover: coverSvg(title, "", id),
    authors: [],
    contributors: [],
  });
}

/** Books with broken links, by id. */
const BROKEN: Record<number, RepairCounts> = {
  3: { covers: 1, paths: 0, unlinked: 0, remaining: 0 },
  5: { covers: 0, paths: 214, unlinked: 3, remaining: 0 },
  8: { covers: 0, paths: 0, unlinked: 0, remaining: 2 },
};

const params = new URLSearchParams(location.search);
// `?setup` starts as a first launch: an empty library and setup not seen.
const firstLaunch = params.has("setup");
const bookTemplate = books[0];
if (firstLaunch) books = [];

/** A library the site's app snapshot injects (site/scripts/snapshot-app.mjs):
 * public-domain first editions with their covers, in place of the sample. */
interface ShowcaseBook {
  title: string;
  authors: string[];
  series?: string;
  series_index?: string;
  tags: string[];
  /** A data URL. */
  cover: string;
  published: string;
  /** Percent read, or finished. */
  reading?: number | "finished";
}
const showcase = (window as { __PARALLAX_SHOWCASE__?: ShowcaseBook[] })
  .__PARALLAX_SHOWCASE__;
if (showcase) {
  books = showcase.map((b, i) => ({
    ...bookTemplate,
    id: bookId(i + 1),
    title: b.title,
    authors: b.authors,
    series: b.series ?? null,
    series_index: b.series_index ?? null,
    tags: b.tags,
    publisher: null,
    published: `${b.published}-01-01T00:00:00+00:00`,
    description: null,
    identifiers: [],
    words: 80_000 + ((i * 37_000) % 160_000),
    pages: 260 + ((i * 130) % 520),
    pages_estimated: false,
    original_name: `${b.title}.epub`,
    has_cover: true,
    cover: b.cover,
    contributors: [],
    annotations: 0,
    reading:
      b.reading === undefined
        ? null
        : {
            device_serial: deviceSerial("N000000000001"),
            status: b.reading === "finished" ? "finished" : "reading",
            percent: b.reading === "finished" ? 100 : b.reading,
            last_read: "2026-11-08T20:00:00Z",
            time_spent_secs: 3600 * (i + 2),
            seen_at: "2026-11-10T00:00:00Z",
          },
  }));
}
// `?books=10000` swaps in a generated library of that many books.
const synthetic = Number(params.get("books"));
if (synthetic > 0) books = syntheticBooks(synthetic, bookTemplate);
// `?kobo=later` connects the Kobo a few seconds in; `?kobo=none` never does.
const koboFrom =
  params.get("kobo") === "none"
    ? Infinity
    : params.get("kobo") === "later"
      ? Date.now() + 5000
      : 0;

// `?untested` connects a model without recorded hardware checks.
const untested = params.has("untested") || params.has("readonly");
// `?kindle` connects a Kindle over MTP instead; `?kindle=busy` one another
// app is holding, and `?kindle=drive` one mounted as a drive.
const kindleMode = params.get("kindle");
const kindle = params.has("kindle");
const kindleDevice: DeviceInfo = {
  kind: "kindle",
  model: "Kindle Paperwhite 6",
  firmware: kindleMode === "drive" ? "" : "5.18.1",
  serial: deviceSerial("G0033W0000000000"),
  mount: deviceAddress(
    kindleMode === "drive" ? "/Volumes/Kindle" : "mtp:G0033W0000000000",
  ),
  transport: kindleMode === "drive" ? "drive" : "mtp",
  capabilities: {
    native_collections: false,
    series: false,
    reading_progress: true,
    reading_time: true,
  },
  screen: { width: 1264, height: 1680, colour: false, source: "model" },
  read_only: null,
  unavailable:
    kindleMode === "busy"
      ? "Another app is using your Kindle. Quit Amazon's Send to Kindle, Android File Transfer or OpenMTP, then unplug your Kindle and plug it in again."
      : null,
  tested: false,
};
// `?kindle_email=name@kindle.com` starts with Send to Kindle set up.
let kindleEmail: EmailSettings = {
  to: params.get("kindle_email") ?? "",
  host: "",
  port: null,
  user: "",
  from: "",
  tls: false,
};
let kindlePassword = false;
const koboDevice: DeviceInfo = {
  kind: "kobo",
  model: params.has("readonly")
    ? "Tolino Shine Color"
    : untested
      ? "Kobo Clara BW"
      : "Kobo Libra 2",
  firmware: "4.38.23697",
  serial: deviceSerial("N000000000001"),
  mount: deviceAddress("/Volumes/KOBOeReader"),
  capabilities: {
    native_collections: true,
    series: true,
    reading_progress: true,
    reading_time: true,
  },
  screen: { width: 1264, height: 1680, colour: false, source: "model" },
  // `?readonly` previews a Kobo the app won't change.
  read_only: new URLSearchParams(location.search).has("readonly")
    ? "the Tolino Shine Color runs Tolino's version of Kobo's software, which stores data differently"
    : null,
  tested: !untested,
  transport: "drive",
  unavailable: null,
};
const device = kindle ? kindleDevice : koboDevice;
const dismissed = new Set<string>();
const settings = new Map<string, string>();
const health = { missing: true, duplicates: true, images: 23 };
/** A few library books on Goodreads shelves, by library id. */
const goodreadsMatches = new Map<BookId, GoodreadsMatch>(
  [
    [0, "read", 5, ["favorites"]],
    [1, "read", 4, []],
    [3, "currently_reading", null, []],
    [6, "to_read", null, ["sci-fi"]],
  ].map(([i, shelf, rating, shelves]) => [
    books[i as number]?.id ?? bookId(i as number),
    {
      goodreads_id: `gr${i}`,
      shelf: shelf as GoodreadsMatch["shelf"],
      rating: rating as number | null,
      date_read: null,
      shelves: shelves as string[],
    },
  ]),
);

const onDevice = new Map<BookId, string>([
  [bookId(3), "2026-10-01T00:00:00Z"],
  [bookId(5), "2026-10-01T00:00:00Z"],
]);
// A comic that was on the Kobo as its original CBZ before it was added to
// the library, so updating it changes only its details.
// `?setup` empties the library, so the comic may not be there.
const originalComic = books.find((b) => b.title === "Signal Fires Vol. 1")?.id;
if (originalComic !== undefined)
  onDevice.set(originalComic, "2026-10-01T00:00:00Z");
const pendingImport = new Set<BookId>();
const deviceOnlyBooks = new Map<BookId, LibraryBook>();
const shelves = new Map<string, Set<ContentId>>([["Favourites", new Set()]]);
// `?shelves=N` adds N collections, some with long names, to check the sidebar.
for (
  let i = 1;
  i <= Number(new URLSearchParams(location.search).get("shelves"));
  i++
)
  shelves.set(
    i % 5
      ? `Collection ${i}`
      : `27 of 1987 Locus Award for All-Time Best Fantasy Novel ${i}`,
    new Set(),
  );
const shelvesOf = (id: ContentId) =>
  [...shelves].filter(([, ids]) => ids.has(id)).map(([n]) => n);
let rules: Rule[] = [
  { id: ruleId(1), kind: "series", enabled: true, min_books: 2, prefix: "" },
];
let nextRuleId = 2;
/** Books on the mock device with what rules look at. */
const ruleItems = () => [
  ...books
    .filter((b) => onDevice.has(b.id))
    .map((b) => ({
      id: koboContentId(b.id),
      title: b.title,
      series: b.series,
      authors: b.authors,
      tags: b.tags,
    })),
  ...storeBooks.map((b) => ({
    id: b.id,
    title: b.title,
    series: b.series,
    authors: b.author ? [b.author] : [],
    tags: [],
  })),
];
function mockPlan() {
  const groups = new Map<string, { ids: ContentId[]; titles: string[] }>();
  for (const r of rules.filter((x) => x.enabled)) {
    const byKey = new Map<string, typeof items>();
    const items = ruleItems();
    for (const it of items) {
      const keys =
        r.kind === "series"
          ? it.series
            ? [it.series]
            : []
          : r.kind === "tag"
            ? it.tags
            : it.authors;
      for (const k of keys) byKey.set(k, [...(byKey.get(k) ?? []), it]);
    }
    for (const [k, members] of byKey) {
      if (members.length < r.min_books) continue;
      const name = r.prefix + k;
      const g = groups.get(name) ?? { ids: [], titles: [] };
      for (const m of members)
        if (!shelves.get(name)?.has(m.id) && !g.ids.includes(m.id)) {
          g.ids.push(m.id);
          g.titles.push(m.title);
        }
      groups.set(name, g);
    }
  }
  return [...groups]
    .filter(([, g]) => g.ids.length)
    .map(([name, g]) => ({
      name,
      new: !shelves.has(name),
      content_ids: g.ids,
      titles: g.titles,
    }));
}
const koboContentId = (id: BookId) =>
  contentId(`file:///mnt/onboard/KEpub/book-${id}.kepub.epub`);
// `?onkobo=N` puts the first N books on the mock device. Some await import and
// are in a collection, which makes their list rows taller than the rest.
for (
  let n = 1;
  n <= Number(new URLSearchParams(location.search).get("onkobo"));
  n++
) {
  const id = bookId(n);
  onDevice.set(id, "2026-10-01T00:00:00Z");
  if (id % 150 === 0) {
    pendingImport.add(id);
    shelves.get("Favourites")!.add(koboContentId(id));
  }
}
let storeBooks: DeviceBook[] = [
  ["Endurance", "Alfred Lansing", "reading", 63, "2026-10-29T20:00:00Z"],
  ["What If?", "Randall Munroe", "reading", 8, "2024-10-11T10:00:00Z"],
  [
    "We Are Legion (We Are Bob)",
    "Dennis E. Taylor",
    "finished",
    100,
    "2026-07-13T10:00:00Z",
  ],
  ["Underland", "Robert Macfarlane", "unread", 0, null],
].map(([title, author, status, pct, last], i) => ({
  id: contentId(`file:///mnt/onboard/KEpub/Nonfiction/${title}.kepub.epub`),
  title: title as string,
  author: author as string,
  path: devicePath(`KEpub/Nonfiction/${title}.kepub.epub`),
  sideloaded: true,
  series: i === 2 ? "Bobiverse" : null,
  series_number: i === 2 ? "1" : null,
  read_status: status as DeviceBook["read_status"],
  percent_read: pct as number,
  last_read: last as string | null,
  reading_time_secs: null,
  pending_import: false,
  cover: null,
  added: "2024-10-09T15:27:08Z",
  file_size: 1_000_000,
  collections: [],
}));
/** A book as the app answers with it. */
const answer = (id: BookId): LibraryBook => {
  const book = books.find((b) => b.id === id);
  if (!book) throw `no book with id ${id}`;
  return book;
};
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let upscaleCancels = 0;
let detailedCancels = 0;

let backupPolicy: BackupPolicy = { keep: "history", max_bytes: 500_000_000 };
let backupBytes = 23_400_000;
let readerAppearance: ReaderSettings = { ...DEFAULT_SETTINGS };
const SETTING_KEYS = [
  "google_books_key",
  "metron_token",
  "review_on_add",
  "theme",
  "open_view",
  "last_view",
  "reader_windows",
  "kobo_series",
  "kobo_rules",
  "kobo_positions",
  "kobo_reader_sync",
  "kobo_firmware_check",
  "eject_after_send",
  "updates_auto",
  "updates_download",
  "kepub_hyphenation",
  "kepub_smart_punctuation",
  "kepub_fullscreen_fixes",
  "kepub_css",
  "library_saved_searches",
  "saved_searches",
  "export_options",
  "watch_folder",
  "watch_folder_trash",
  "kobo_layout",
  "kobo_layout_font",
  "kobo_layout_size",
  "kobo_layout_line_height",
  "kobo_layout_margins",
  "kobo_layout_alignment",
  "kindle_page_numbers",
  "kindle_free_from_photos",
] satisfies readonly SettingKey[];

/** `?theme=sepia` in the URL starts the mock with that theme. */
function seedSettings() {
  const theme = params.get("theme");
  if (theme) settings.set("theme", theme);
  // Outside `?setup`, the mock is a library that's long past first launch.
  if (!firstLaunch) settings.set("setup", "done");
}

/** Answers commands as the app would. */
export type Mocked = {
  [C in Command]?: (
    args: Args<C>,
  ) => Promise<Answer<C> extends void ? void | null : Answer<C>>;
};

export function installMockBackend(label = "main") {
  mockWindows(label);
  seedSettings();
  // Cover "paths" are already data URLs here.
  (
    window as unknown as {
      __TAURI_INTERNALS__: { convertFileSrc: (p: string) => string };
    }
  ).__TAURI_INTERNALS__.convertFileSrc = (p) => p;

  const mocked: Mocked = {
    ...mockSearch(() => books, params),

    async list_devices() {
      return Date.now() >= koboFrom ? [device] : [];
    },

    async library_list() {
      return books.map((book) => {
        const summary: Book & ListedBookSummary = {
          ...book,
          reading: book.reading ?? undefined,
        };
        delete summary.contributors;
        delete summary.language;
        delete summary.publisher;
        delete summary.published;
        delete summary.description;
        delete summary.identifiers;
        delete summary.words;
        return summary;
      });
    },

    async library_book_detail(a) {
      const book = books.find((b) => b.id === a.id);
      if (!book) throw `no book with id ${String(a.id)}`;
      return {
        contributors: book.contributors ?? null,
        language: book.language ?? null,
        publisher: book.publisher ?? null,
        published: book.published ?? null,
        description: book.description ?? null,
        identifiers: book.identifiers ?? [],
        metadata_origins: book.metadata_origins,
        words: book.words ?? null,
      };
    },

    async books_on_device() {
      return books.flatMap((book) => {
        const sentAt = onDevice.get(book.id);
        return sentAt
          ? [
              {
                book_id: book.id,
                device_path: devicePath(
                  book.id === originalComic
                    ? `Comics/${book.title}.cbz`
                    : `KEpub/book-${book.id}.kepub.epub`,
                ),
                content_id: koboContentId(book.id),
                sent_at: sentAt,
                stale: book.modified_at > sentAt,
                original_comic: book.id === originalComic,
              },
            ]
          : [];
      });
    },

    async device_books() {
      await sleep(300);
      return [
        ...[...books, ...deviceOnlyBooks.values()]
          .filter((b) => onDevice.has(b.id))
          .map((b): DeviceBook => ({
            cover: null,
            pending_import: pendingImport.has(b.id),
            id: koboContentId(b.id),
            title: b.title,
            author: b.authors.join(", "),
            path: devicePath(
              kindle
                ? `documents/book-${b.id}.azw3`
                : `KEpub/book-${b.id}.kepub.epub`,
            ),
            sideloaded: true,
            series: kindle ? null : b.series,
            series_number: kindle ? null : b.series_index,
            read_status: kindle && b.id % 3 === 0 ? "reading" : "unread",
            percent_read: kindle && b.id % 3 === 0 ? 42 : 0,
            last_read: null,
            reading_time_secs: null,
            added: onDevice.get(b.id)!,
            file_size: b.file_size,
            collections: [],
          })),
        ...storeBooks,
      ]
        .map((b) => ({ ...b, collections: kindle ? [] : shelvesOf(b.id) }))
        .sort((x, y) => x.title.localeCompare(y.title));
    },

    async remove_from_device(a) {
      const ids = a.contentIds;
      await sleep(600);
      for (let completed = 0; completed < ids.length; completed++) {
        for (const file_fraction of [0, 0.2, 0.4, 0.6, 0.8, 0.99]) {
          a.progress?.onmessage({
            completed,
            total: ids.length,
            title: null,
            file_fraction,
          });
          await sleep(100);
        }
      }
      a.progress?.onmessage({
        completed: ids.length,
        total: ids.length,
        title: null,
        file_fraction: 0,
      });
      if (ids.some((id) => id.includes("Old Book"))) health.missing = false;
      storeBooks = storeBooks.filter((b) => !ids.includes(b.id));
      const copies = new Map(
        [...onDevice.keys()].map((id) => [koboContentId(id), id]),
      );
      for (const content of ids) {
        const id = copies.get(content);
        if (id !== undefined) {
          onDevice.delete(id);
          pendingImport.delete(id);
          deviceOnlyBooks.delete(id);
        }
      }
      return ids.map((content_id) => ({
        content_id,
        book_id:
          books.find((book) => koboContentId(book.id) === content_id)?.id ??
          null,
        result: { Ok: null },
      }));
    },

    async list_collections() {
      if (kindle) throw new Error("not a Kobo");
      return [...shelves]
        .map(([name, ids]) => ({ name, book_count: ids.size }))
        .sort((x, y) => x.name.localeCompare(y.name));
    },

    async folder_groups() {
      return [
        { folder: "Nonfiction", content_ids: storeBooks.map((b) => b.id) },
        { folder: "Classics", content_ids: [koboContentId(bookId(5))] },
      ];
    },

    async reconcile_device() {
      return {
        series: 0,
        grouped: 0,
        positions: 0,
        layout: 0,
        places: { to_reader: 0, to_kobo: 0 },
        reading: 0,
        annotations: 0,
      };
    },

    async kobo_firmware_check() {
      return null;
    },

    async kindle_email_settings() {
      return { ...kindleEmail, password_saved: kindlePassword };
    },

    async kindle_email_settings_set(a) {
      const { password, ...rest } = a.update;
      kindleEmail = { ...rest, port: rest.port ?? null };
      if (password !== null) kindlePassword = password !== "";
      return null;
    },

    async kindle_email_send(a) {
      const ids = a.ids;
      if (!kindleEmail.to.endsWith("@kindle.com"))
        throw new Error(
          "Add your Kindle's email address (it ends in @kindle.com) in Settings › Kindle.",
        );
      for (const [i, id] of ids.entries()) {
        const base = {
          index: i + 1,
          total: ids.length,
          file: books.find((b) => b.id === id)?.title ?? String(id),
        };
        a.progress?.onmessage({ stage: "preparing", ...base });
        await sleep(400);
        a.progress?.onmessage({
          stage: "done",
          ...base,
          device_path: devicePath(kindleEmail.to),
        });
      }
      return ids.map((id) => ({
        source: String(id),
        book_id: id,
        result: {
          Ok: {
            device_path: devicePath(kindleEmail.to),
            content_id: contentId(""),
            bytes: 1_000_000,
            skipped_pages: [],
            details_only: false,
          },
        },
      }));
    },

    async library_export(a) {
      return a.ids.map((id) => ({
        book_id: id,
        title: `Book ${id}`,
        result: { Ok: `${a.destination}/Book ${id}.epub` },
      }));
    },

    async archive_settings() {
      return 0;
    },

    async archive_use_settings() {
      return 0;
    },

    async watch_folder_added() {
      return null;
    },

    async set_reading_layout(a) {
      return a.contentIds.length;
    },

    async rules_list() {
      return rules;
    },

    async rules_save(a) {
      const rule = { ...a.rule, id: a.id ?? ruleId(nextRuleId++) };
      rules = [...rules.filter((r) => r.id !== rule.id), rule].sort(
        (x, y) => x.id - y.id,
      );
      return rule;
    },

    async rules_delete(a) {
      rules = rules.filter((r) => r.id !== a.id);
      return null;
    },

    async rules_preview() {
      return mockPlan();
    },

    async rules_apply() {
      const plan = mockPlan();
      for (const p of plan) {
        const set = shelves.get(p.name) ?? new Set<ContentId>();
        p.content_ids.forEach((id) => set.add(id));
        shelves.set(p.name, set);
      }
      return plan.reduce((n, p) => n + p.content_ids.length, 0);
    },

    async change_collections(a) {
      for (const c of a.changes) {
        if (c.kind === "create")
          shelves.set(c.name, shelves.get(c.name) ?? new Set());
        if (c.kind === "delete") shelves.delete(c.name);
        if (c.kind === "rename") {
          shelves.set(c.to, shelves.get(c.from) ?? new Set());
          shelves.delete(c.from);
        }
        if (c.kind === "add") {
          const set = shelves.get(c.name) ?? new Set();
          c.content_ids.forEach((id) => set.add(id));
          shelves.set(c.name, set);
        }
        if (c.kind === "remove")
          c.content_ids.forEach((id) => shelves.get(c.name)?.delete(id));
      }
      return null;
    },

    async tidy_device() {
      return 68;
    },

    async device_history() {
      const written = (content_id: ContentId, path: string): ManagedBook => ({
        content_id,
        path: devicePath(path),
        sha256: fileHash(""),
        size: 1_000_000,
        first_written: "2026-10-31T09:12:00Z",
        last_written: "2026-10-31T09:12:00Z",
        parallax_version: "0.1.0",
        writes: 1,
      });
      const stamp = (at: string, v: string) => ({
        at,
        parallax_version: v,
        firmware: "4.38.23697",
        db_version: 174,
      });
      return {
        device: {
          format: 1,
          device_id: "6f1c2b9e-3a1d-4c52-9a8e-2d1f0c7b5e44",
          serial: deviceSerial("N418xxxxxxxx"),
          first_write: stamp("2026-10-31T09:12:00Z", "0.1.0"),
          last_write: stamp("2026-10-31T14:02:00Z", "0.1.0"),
        },
        books: [
          written(koboContentId(bookId(1)), "KEpub/Dune.kepub.epub"),
          written(koboContentId(bookId(5)), "KEpub/Pride.kepub.epub"),
        ],
        log: [
          {
            at: "2026-10-31T14:02:00Z",
            parallax_version: "0.1.0",
            op: "collection",
            content_ids: [koboContentId(bookId(1))],
            detail: "add to “Favourites”",
            backup: "KoboReader-20261031-140200.000.sqlite",
          },
          {
            at: "2026-10-31T13:40:00Z",
            parallax_version: "0.1.0",
            op: "replace",
            content_ids: [koboContentId(bookId(5))],
            detail: "Pride and Prejudice",
            error: "the Kobo database is busy",
          },
          {
            at: "2026-10-31T09:12:00Z",
            parallax_version: "0.1.0",
            op: "send",
            content_ids: [koboContentId(bookId(1))],
          },
        ],
        problems: [],
        changed: [koboContentId(bookId(5))],
        missing: [],
      };
    },

    async update_books(a) {
      const ids = a.ids;
      for (const [i, id] of ids.entries()) {
        const base = { index: i + 1, total: ids.length, file: String(id) };
        await simulateCopy(a.progress, base);
        a.progress?.onmessage({
          stage: "done",
          ...base,
          device_path: devicePath("KEpub/x.kepub.epub"),
        });
        onDevice.set(id, new Date().toISOString());
      }
      return ids.map((id) => ({
        source: String(id),
        book_id: id,
        result: {
          Ok: {
            device_path: devicePath("KEpub/x.kepub.epub"),
            content_id: koboContentId(id),
            bytes: id === originalComic ? 0 : 1_000_000,
            skipped_pages: [],
            details_only: id === originalComic,
          },
        },
      }));
    },

    async comic_transfer_estimate() {
      return {
        bytes: 126_000_000,
        free: 4_000_000_000,
        width: 1264,
        height: 1680,
        source: "model",
      };
    },

    async library_comic_spreads() {
      return 9;
    },

    async library_set_comic_kind(a) {
      books = books.map((b) =>
        b.id === a.id
          ? {
              ...b,
              kind: a.kind,
              direction: a.direction,
            }
          : b,
      );
      return answer(a.id);
    },

    async library_update(a) {
      const edit = a.edit;
      books = books.map((b) =>
        b.id === a.id
          ? { ...b, ...edit, modified_at: new Date().toISOString() }
          : b,
      );
      return answer(a.id);
    },

    async library_snapshots() {
      return [
        {
          file: "library-20261105-181200.000.sqlite",
          at: "2026-11-05T18:12:00Z",
          op: "remove",
          detail: "Dune",
          books: books.length + 1,
        },
        {
          file: "library-20261103-091500.000.sqlite",
          at: "2026-11-03T09:15:00Z",
          op: "tidy",
          detail: null,
          books: books.length + 1,
        },
      ];
    },

    async library_restore() {
      return {
        safety_snapshot: "library-20261106-120000.000.sqlite",
        restored: 1,
        set_aside: 0,
        lost: [],
      };
    },

    async device_backups() {
      return [
        {
          file: "KoboReader-20261105-120000.000.sqlite",
          at: "2026-11-05T12:00:00Z",
          entries: [
            {
              at: "2026-11-05T12:00:01Z",
              parallax_version: "0.1.0",
              op: "remove",
              content_ids: [koboContentId(bookId(1)), koboContentId(bookId(5))],
            },
          ],
          removed_files: 2,
          db_version: 174,
          blocked: null,
        },
        {
          file: "KoboReader-20261031-140200.000.sqlite",
          at: "2026-10-31T14:02:00Z",
          entries: [
            {
              at: "2026-10-31T14:02:00Z",
              parallax_version: "0.1.0",
              op: "collection",
              content_ids: [koboContentId(bookId(1))],
            },
          ],
          removed_files: 0,
          db_version: 174,
          blocked: null,
        },
        {
          file: "KoboReader-20260901-100000.000.sqlite",
          at: "2026-09-01T10:00:00Z",
          entries: [],
          removed_files: 0,
          db_version: 170,
          blocked:
            "this backup is from database version 170, and the Kobo is now on 174",
        },
      ];
    },

    async device_restore() {
      return {
        safety_backup: "KoboReader-20261106-120000.000.sqlite",
        files_restored: 2,
      };
    },

    async library_remove(a) {
      const ids = a.ids;
      await sleep(450);
      for (const [i, id] of ids.entries()) {
        a.progress?.onmessage({ completed: i, total: ids.length, title: null });
        await sleep(220);
        const book = books.find((book) => book.id === id);
        if (book && onDevice.has(id)) deviceOnlyBooks.set(id, book);
        books = books.filter((b) => b.id !== id);
      }
      return null;
    },

    async goodreads_insights() {
      // `?setup` starts with nothing imported from Goodreads.
      return firstLaunch ? emptyInsights() : mockInsights(books);
    },

    async goodreads_matches() {
      return Object.fromEntries(goodreadsMatches);
    },

    async goodreads_edit(a) {
      const id = a.goodreadsId;
      const edit = a.edit;
      for (const [bookId, m] of goodreadsMatches) {
        if (m.goodreads_id !== id) continue;
        if (edit.shelf) m.shelf = edit.shelf;
        if (edit.rating != null)
          m.rating = edit.rating === 0 ? null : edit.rating;
        m.shelves = [
          ...m.shelves.filter((n) => !edit.remove_shelves?.includes(n)),
          ...(edit.add_shelves ?? []).filter((n) => !m.shelves.includes(n)),
        ];
        goodreadsMatches.set(bookId, m);
        return goodreadsBook(
          m,
          books.find((b) => b.id === bookId),
        );
      }
      throw "that book isn't on your Goodreads shelves";
    },

    async goodreads_plan() {
      return {
        added: 12,
        updated: 2,
        unchanged: 0,
        skipped: 0,
        conflicts: [],
        missing: [],
        summary: {
          books: 14,
          read: 9,
          to_read: 4,
          currently_reading: 1,
          shelves: [
            { name: "favorites", books: 3, new: true },
            { name: "sci-fi", books: 5, new: true },
          ],
          in_library: goodreadsMatches.size,
        },
      };
    },

    async goodreads_import() {
      return {
        added: 12,
        updated: 2,
        unchanged: 0,
        skipped: 0,
        kept: 0,
        removed: 0,
        kept_yours: 0,
        took_goodreads: 0,
      };
    },

    async library_import(a) {
      const paths = a.paths;
      for (const [i, path] of paths.entries()) {
        a.progress?.onmessage({
          completed: i,
          total: paths.length,
          title: path.split("/").at(-1) ?? null,
        });
        await sleep(320);
      }
      return paths.map((path) => {
        const name = path.split("/").pop() ?? path;
        if (name.startsWith("broken"))
          return {
            path,
            outcome: { Err: "not a valid EPUB: no container.xml" },
          };
        const id = bookId(Math.max(...books.map((b) => b.id)) + 1);
        const book = {
          ...books[0],
          id,
          title: name.replace(/\.epub$/, ""),
          authors: name.startsWith("no_author") ? [] : ["A New Author"],
          series: null,
          series_index: null,
          tags: [],
          cover: name.startsWith("The") ? books[0].cover : null,
          has_cover: name.startsWith("The"),
          original_name: name,
        };
        books = [...books, book];
        return {
          path,
          outcome: {
            Ok: { kind: "added", book, possible_duplicate_of: null },
          },
        };
      });
    },

    async library_review(a) {
      const ids = a.ids;
      const findings = ids.flatMap((id) => {
        const b = books.find((x) => x.id === id);
        const found = (issue: Issue) => ({
          issue,
          book_id: id,
          detail: "",
        });
        // Imports from calibre aren't really added here.
        if (!b) return [found("no_genre")];
        return [
          ...(b.tags.length ? [] : [found("no_genre")]),
          ...(b.authors.length ? [] : [found("no_author")]),
          ...(b.title.includes("_") ? [found("title_from_file")] : []),
          ...(b.has_cover ? [] : [found("no_cover")]),
          ...(b.has_cover && id % 3 === 0 ? [found("small_cover")] : []),
        ];
      });
      return { findings, duplicates: [], bulk: ids.length > 25 };
    },

    async send_books(a) {
      const ids = a.ids;
      for (const [i, id] of ids.entries()) {
        const book = books.find((book) => book.id === id);
        const base = {
          index: i + 1,
          total: ids.length,
          file: book?.title ?? String(id),
        };
        for (const stage of ["preparing", "converting"] as const) {
          a.progress?.onmessage({ stage, ...base });
          await sleep(250);
        }
        if (book?.format === "cbz") {
          for (const page of [0, 1, 60, 120, 180, 219]) {
            a.progress?.onmessage({
              stage: "processing_comic",
              ...base,
              page,
              pages: 219,
            });
            await sleep(180);
          }
        }
        await simulateCopy(a.progress, base);
        a.progress?.onmessage({
          stage: "done",
          ...base,
          device_path: devicePath("KEpub/x.kepub.epub"),
        });
        onDevice.set(id, new Date().toISOString());
        pendingImport.add(id);
      }
      return {
        // `?unfiled` sends books that then can't join their collections.
        filing_error: params.has("unfiled")
          ? "your Kobo's database is in use by another program. Quit calibre and any other program that opens it, then try again"
          : null,
        outcomes: ids.map((id) => ({
          source: String(id),
          book_id: id,
          result: {
            Ok: {
              device_path: devicePath("KEpub/x.kepub.epub"),
              content_id: koboContentId(id),
              bytes: 1_000_000,
              skipped_pages: [],
              details_only: false,
            },
          },
        })),
      };
    },

    async genres_plan(a) {
      return {
        tags: [
          {
            from: "Sci-Fi",
            to: "Science Fiction",
            book_ids: bookIds(1, 2, 3),
            exact: true,
          },
          {
            from: "Non-Fiction",
            to: "Nonfiction",
            book_ids: bookIds(4),
            exact: true,
          },
          {
            from: "Space Opera",
            to: "Science Fiction",
            book_ids: bookIds(2),
            exact: false,
          },
        ],
        collections: a.mount
          ? [
              {
                from: "Sci-Fi",
                to: "Science Fiction",
                books: 21,
                merge: false,
              },
              {
                from: "SciFi",
                to: "Science Fiction",
                books: 2,
                merge: true,
              },
            ]
          : [],
      };
    },

    async genres_apply(a) {
      const choice = a.choice;
      await sleep(400);
      return {
        books: choice.tags.length * 2,
        collections: choice.collections.length,
      };
    },

    async reading_stats() {
      const b = (
        title: string,
        author: string,
        extra: Record<string, unknown>,
      ) => ({
        content_id: contentId(title),
        title,
        author,
        percent: 0,
        time_secs: null,
        left_secs: null,
        last_read: null,
        finished_at: null,
        times_finished: 0,
        on_device: true,
        ...extra,
      });
      const finished = [
        ["We Are Legion (We Are Bob)", "Dennis E. Taylor", "2026-07-13"],
        ["Dungeon Crawler Carl", "Matt Dinniman", "2026-04-11"],
        ["A Mage of No Renown", "Kel Kade", "2026-03-16"],
        ["Red Rising", "Pierce Brown", "2024-10-10"],
        ["The Will of the Many", "James Islington", "2024-10-08"],
        ["The Hobbit", "J. R. R. Tolkien", "2024-01-05"],
        ...Array.from({ length: 14 }, (_, i) => [
          `Manga Volume ${i + 1}`,
          "Someone",
          `2023-12-${String(10 + i).padStart(2, "0")}`,
        ]),
        ["The Name of the Wind", "Rothfuss, Patrick", "2023-03-07"],
      ].map(([title, author, at], i) =>
        b(title, author, {
          percent: 100,
          finished_at: `${at}T20:00:00Z`,
          times_finished: i === 0 ? 2 : 1,
          on_device: i > 2 && i < 5,
        }),
      );
      const reading = [
        b("Iron Gold", "Pierce Brown", {
          percent: 7,
          time_secs: 14_400,
          left_secs: 103_000,
          last_read: "2026-10-30T20:00:00Z",
        }),
        b("I, Robot", "Isaac Asimov", {
          percent: 38,
          time_secs: 10_400,
          left_secs: 9_800,
          last_read: "2026-09-06T00:12:45Z",
        }),
        b("The Time Machine", "H. G. Wells", {
          percent: 20,
          time_secs: 2_100,
          left_secs: 7_900,
          last_read: "2026-06-19T21:31:50Z",
        }),
      ];
      return {
        device_serial: deviceSerial("N000"),
        taken_at: "2026-11-04T22:00:00Z",
        stats: {
          device_model: "Kobo Libra 2",
          total_secs: 58_680,
          books_on_device: 90,
          reading,
          finished,
          most_time: [...reading].sort(
            (x, y) => (y.time_secs ?? 0) - (x.time_secs ?? 0),
          ),
        },
      };
    },

    async calibre_default_library() {
      return "/Users/you/Calibre Library";
    },

    async calibre_preview() {
      return {
        total: 7,
        new: 4,
        already: 1,
        no_epub: [
          ["PDF", 1],
          ["AZW3, MOBI", 1],
        ],
      };
    },

    async calibre_import(a) {
      const titles = [
        "Hyperion",
        "The Fall of Hyperion",
        "Pandora's Star",
        "The Shadow of the Gods",
        "Dune",
        "A Scanned Book",
        "Kindle Thing",
      ];
      for (const [i, title] of titles.entries()) {
        a.progress?.onmessage({ completed: i, total: titles.length, title });
        await sleep(200);
      }
      return titles.map((title, i) => ({
        calibre_id: calibreId(i + 1),
        title,
        result:
          i < 4
            ? { Ok: { kind: "added", book_id: bookId(100 + i) } }
            : i === 4
              ? { Ok: { kind: "matched", book_id: bookId(1) } }
              : {
                  Ok: {
                    kind: "skipped",
                    reason: i === 5 ? "no EPUB (PDF)" : "no EPUB (AZW3, MOBI)",
                  },
                },
      }));
    },

    async import_from_device(a) {
      const wanted = a.contentIds;
      const all = [
        ...books
          .filter((b) => onDevice.has(b.id))
          .map((b) => ({ id: koboContentId(b.id), title: b.title })),
        ...storeBooks,
      ].filter((b) => !wanted || wanted.includes(b.id));
      const outcomes: DeviceImportOutcome[] = [];
      for (const [i, b] of all.entries()) {
        a.progress?.onmessage({
          completed: i,
          total: all.length,
          title: b.title,
        });
        await sleep(250);
        const sideload = storeBooks.find((s) => s.id === b.id);
        if (!sideload) {
          outcomes.push({
            content_id: b.id,
            title: b.title,
            result: {
              Ok: { kind: "skipped", reason: "already in your library" },
            },
          });
          continue;
        }
        const id = bookId(Math.max(0, ...books.map((x) => x.id)) + 1);
        const now = new Date().toISOString();
        books = [
          ...books,
          {
            ...bookTemplate,
            id,
            title: sideload.title,
            authors: [sideload.author ?? "Unknown"],
            series: sideload.series,
            series_index: sideload.series_number,
            tags: [],
            original_name: `${sideload.title}.epub`,
            has_cover: false,
            cover: null,
            added_at: now,
            modified_at: now,
          },
        ];
        onDevice.set(id, now);
        storeBooks = storeBooks.filter((s) => s.id !== b.id);
        outcomes.push({
          content_id: b.id,
          title: b.title,
          result: { Ok: { kind: "added", book_id: id } },
        });
      }
      return outcomes;
    },

    async library_repair(a) {
      await sleep(500);
      books = books.map((b) =>
        a.ids.includes(b.id) ? { ...b, repaired: true } : b,
      );
      return books.filter((b) => a.ids.includes(b.id));
    },

    async tune_up_start() {
      await sleep(800);
      const broken = books.filter((b) => b.id in BROKEN && !b.repaired);
      const spelled = books.filter((b) => b.tags.includes("Sci-Fi"));
      books = books.map((b) => ({
        ...b,
        repaired: b.repaired || b.id in BROKEN,
        tags: b.tags.map((t) => (t === "Sci-Fi" ? "Science Fiction" : t)),
      }));
      return { repaired: broken.length, retagged: spelled.length };
    },

    async library_check() {
      for (const [i] of books.entries()) {
        await emit("check-progress", {
          index: i + 1,
          total: books.length,
          title: "",
        });
        await sleep(40);
      }
      const findings: Finding[] = [
        { check: "small_cover", book_ids: bookIds(2), detail: "521×850" },
        { check: "small_cover", book_ids: bookIds(4), detail: "655×1000" },
        ...books
          .filter((b) => !b.has_cover)
          .map((b): Finding => ({
            check: "no_cover",
            book_ids: [b.id],
            detail: "",
          })),
        ...books
          .filter((b) => !b.authors.length)
          .map((b): Finding => ({
            check: "no_author",
            book_ids: [b.id],
            detail: "",
          })),
        ...books
          .filter((b) => b.id in BROKEN)
          .map((b) => ({ book: b, repairs: BROKEN[b.id] }))
          .filter(({ book, repairs }) => !book.repaired || repairs.remaining)
          .map(({ book, repairs }): Finding => ({
            check: "broken_links",
            book_ids: [book.id],
            detail: "images/cover.jpg",
            repairs: book.repaired
              ? { ...repairs, covers: 0, paths: 0, unlinked: 0 }
              : repairs,
          })),
        {
          check: "series_gap",
          book_ids: bookIds(6, 7),
          detail: "Gentleman Bastard: #3 missing",
        },
        {
          check: "embedded_fonts",
          book_ids: bookIds(1),
          detail: "OEBPS/Fonts/Serif.otf",
        },
        {
          check: "clutter",
          book_ids: bookIds(5),
          detail: "__MACOSX/OEBPS/._c1.xhtml",
        },
      ];
      return findings;
    },

    async annotations_list(a) {
      return a.id === 3
        ? [
            {
              id: "a1",
              device_serial: deviceSerial("N000000000001"),
              source: "kobo",
              kind: "highlight",
              text: "I must not fear. Fear is the mind-killer.",
              note: null,
              chapter: "Book One: Dune",
              position: 3.4,
              created: "2026-10-20T20:00:00Z",
              modified: null,
              on_device: true,
            },
            {
              id: "a2",
              device_serial: deviceSerial("N000000000001"),
              source: "kobo",
              kind: "note",
              text: "The spice must flow.",
              note: "Compare with the film.",
              chapter: "Book One: Dune",
              position: 3.9,
              created: "2026-10-21T20:00:00Z",
              modified: null,
              on_device: true,
            },
            {
              id: "a3",
              device_serial: deviceSerial("N000000000001"),
              source: "kobo",
              kind: "highlight",
              text: "He who controls the spice controls the universe.",
              note: null,
              chapter: "Book Two: Muad'Dib",
              position: 9.2,
              created: "2026-10-22T20:00:00Z",
              modified: null,
              on_device: false,
            },
            {
              id: "a4",
              device_serial: deviceSerial("N000000000001"),
              source: "kobo",
              kind: "bookmark",
              text: null,
              note: null,
              chapter: "Book Two: Muad'Dib",
              position: 10.1,
              created: null,
              modified: null,
              on_device: true,
            },
          ]
        : [];
    },

    async annotations_export() {
      return 4;
    },

    async highlights_list() {
      return mockHighlights(location.search);
    },

    async highlights_export(a) {
      const exported = a.keys?.length ?? mockHighlights(location.search).length;
      await sleep(300);
      return {
        highlights: exported,
        books: 3,
        folder:
          a.format === "folder"
            ? {
                created: ["Dune - Frank Herbert.md"],
                updated: ["Pride and Prejudice - Jane Austen.md"],
                unchanged: [],
                kept: [
                  {
                    file: "Warbreaker - Brandon Sanderson.md",
                    written_as:
                      "Warbreaker - Brandon Sanderson (new export).md",
                  },
                ],
              }
            : null,
      };
    },

    async book_highlights(a) {
      return mockHighlights(location.search)
        .filter((h) => h.book_id === a.id && h.sources[0] === "parallax")
        .map((h, id) => ({
          id: highlightId(id),
          cfi: h.place?.cfi ?? "",
          href: h.place?.href ?? "",
          fraction: h.place?.fraction ?? 0,
          text: h.text ?? "",
          note: h.note,
          color: h.color ?? "yellow",
          created_at: h.created ?? "",
          updated_at: h.modified ?? h.created ?? "",
        }));
    },

    async device_report() {
      await sleep(300);
      return null;
    },

    async kobo_health() {
      await sleep(300);
      return {
        missing_files: health.missing
          ? [
              {
                path: devicePath("KEpub/Old Book.kepub.epub"),
                content_id: contentId(
                  "file:///mnt/onboard/KEpub/Old Book.kepub.epub",
                ),
                title: "Old Book",
              },
            ]
          : [],
        not_imported: [
          {
            path: devicePath("KEpub/Sent Today.kepub.epub"),
            content_id: contentId(
              "file:///mnt/onboard/KEpub/Sent Today.kepub.epub",
            ),
            title: "Sent Today.kepub.epub",
          },
        ],
        duplicate_collections: health.duplicates
          ? [{ name: "Favourites", copies: 2 }]
          : [],
        orphaned_images: health.images,
        orphaned_image_bytes: health.images * 41_000,
      };
    },

    async clean_images() {
      const n = health.images;
      health.images = 0;
      return [n, n * 41_000];
    },

    async merge_collections() {
      health.duplicates = false;
      return 1;
    },

    async set_reading_status(a) {
      const ids = a.contentIds;
      const status = a.status;
      storeBooks = storeBooks.map((b) =>
        ids.includes(b.id)
          ? {
              ...b,
              read_status: status,
              percent_read:
                status === "finished"
                  ? 100
                  : a.resetPosition
                    ? 0
                    : b.percent_read,
            }
          : b,
      );
      return ids.length;
    },

    async enhance_propose(a) {
      const ids = a.ids;
      const out: Proposal[] = [];
      for (const [i, id] of ids.entries()) {
        const b = books.find((x) => x.id === id);
        if (!b) continue;
        if (!a.metronIssue) {
          await emit("enhance-progress", {
            index: i + 1,
            total: ids.length,
            title: b.title,
          });
        }
        await sleep(120);
        if (b.kind === "comic") {
          const issue = a.metronIssue;
          out.push({
            book_id: id,
            series: null,
            genres: [],
            problems: [],
            ...(issue
              ? {
                  details: {
                    contributors: [],
                    publisher: b.publisher ?? "Sample Press",
                    description:
                      "An encrypted transmission lands in the hands of a young radio operator.",
                    confident: true,
                  },
                  record: {
                    catalog: "metron",
                    url: "https://metron.cloud/issue/signal-fires-1/",
                    issue_id: issue,
                  },
                }
              : {
                  issues: [
                    { id: 1, title: "Signal Fires (2015) #1" },
                    { id: 2, title: "Signal Fires (2020) #1" },
                  ],
                }),
          });
          continue;
        }
        // A volume whose series is here is sure; a lone title is a guess.
        const sibling = books.find(
          (x) => x.series && x.series === b.series && x.authors.length,
        );
        const authors: Pick<Proposal, "authors"> = b.authors.length
          ? {}
          : {
              authors: sibling
                ? {
                    names: sibling.authors,
                    sources: ["Same series in your library"],
                    confident: true,
                  }
                : {
                    names: ["Robin Vale"],
                    sources: ["Open Library"],
                    confident: false,
                  },
            };
        if (b.kind === "manga") {
          out.push({
            book_id: id,
            ...authors,
            series: null,
            genres: b.tags.length
              ? []
              : [
                  {
                    name: "Fantasy",
                    sources: ["Mangainfo"],
                    confident: true,
                  },
                ],
            details: {
              contributors: [],
              description: b.description
                ? null
                : "An apprentice discovers a city where magic lives in the maps. She sets out to redraw the route home before the last ferry leaves.",
              publisher: null,
              confident: false,
            },
            record: {
              catalog: "mangainfo",
              url: "https://mangainfo.com/series/berserk",
              issue_id: null,
            },
            problems: [],
          });
          continue;
        }
        const genres: ProposedGenre[] = b.tags.length
          ? []
          : [
              {
                name: "Nonfiction",
                sources: ["Kobo folder"],
                confident: true,
              },
              {
                name: "Travel & Exploration",
                sources: ["Open Library"],
                confident: true,
              },
              {
                name: "History",
                sources: ["Apple Books"],
                confident: false,
              },
            ];
        out.push({
          book_id: id,
          ...authors,
          series: b.series
            ? null
            : id % 3 === 0
              ? {
                  name: "Dover Thrift Editions",
                  index: null,
                  source: "Wikidata",
                  confident: false,
                }
              : {
                  name: `${b.title.split(" ")[0]} Saga`,
                  index: "1",
                  source: "Wikidata",
                  confident: true,
                },
          genres,
          ...(!b.description && {
            details: {
              contributors: [],
              publisher: null,
              description: `<p>The story of <i>${b.title}</i>, told from the first page to the last.</p>`,
              confident: true,
              source: "Apple Books",
            },
          }),
          problems: id === ids[0] ? ["Google Books: not set up"] : [],
        });
      }
      return out;
    },

    async tune_up_save(a) {
      const accepted = a.accepted;
      const now = new Date().toISOString();
      const updated = [];
      for (const acc of accepted) {
        const b = books.find((x) => x.id === acc.book_id)!;
        const next = {
          ...b,
          series: acc.series ? acc.series[0] : b.series,
          series_index: acc.series ? acc.series[1] : b.series_index,
          tags: [...b.tags, ...acc.genres],
          authors: b.authors.length ? b.authors : (acc.authors ?? b.authors),
          contributors: b.contributors?.length
            ? b.contributors
            : (acc.details?.contributors ?? b.contributors),
          description: b.description ?? acc.details?.description ?? null,
          publisher: b.publisher ?? acc.details?.publisher ?? null,
          identifiers: acc.record
            ? [
                ...(b.identifiers ?? []),
                {
                  scheme: CATALOGS[acc.record.catalog].scheme,
                  value: acc.record.url,
                },
              ]
            : b.identifiers,
          modified_at: now,
        };
        books = books.map((x) => (x.id === b.id ? next : x));
        updated.push(next);
      }
      return updated;
    },

    async enhance_apply(a) {
      const accepted = a.accepted;
      const now = new Date().toISOString();
      const updated = [];
      for (const acc of accepted) {
        const b = books.find((x) => x.id === acc.book_id)!;
        const next = {
          ...b,
          series: acc.series ? acc.series[0] : b.series,
          series_index: acc.series ? acc.series[1] : b.series_index,
          tags: [...b.tags, ...acc.genres],
          authors: b.authors.length ? b.authors : (acc.authors ?? b.authors),
          contributors: b.contributors?.length
            ? b.contributors
            : (acc.details?.contributors ?? b.contributors),
          description: b.description ?? acc.details?.description ?? null,
          publisher: b.publisher ?? acc.details?.publisher ?? null,
          identifiers: acc.record
            ? [
                ...(b.identifiers ?? []),
                {
                  scheme: CATALOGS[acc.record.catalog].scheme,
                  value: acc.record.url,
                },
              ]
            : b.identifiers,
          modified_at: now,
        };
        books = books.map((x) => (x.id === b.id ? next : x));
        updated.push(next);
      }
      return updated;
    },

    async open_metadata_source(a) {
      window.open(a.url, "_blank", "noopener,noreferrer");
      return null;
    },
    // `?update` offers a newer version, and `?update=ready` one that has
    // downloaded already. Installing fails at the end, as the browser
    // can't restart, so the banner's retry shows too.
    async update_available() {
      return params.has("update") && !settings.has("updates_skipped")
        ? {
            version: "0.1.1",
            current: "0.1.0",
            notes: "Adds Check for Updates… to the Parallax menu.",
            ready: params.get("update") === "ready",
          }
        : null;
    },

    async update_install() {
      if (params.get("update") === "ready") {
        await sleep(600);
        throw "the browser preview can't restart Parallax";
      }
      for (let downloaded = 0; downloaded <= 40; downloaded += 4) {
        await emit("update-progress", { downloaded, total: 40 });
        await sleep(150);
      }
      throw "the browser preview can't restart Parallax";
    },

    async update_skip(a) {
      settings.set("updates_skipped", a.version);
      return null;
    },

    async setting_get(a) {
      return settings.get(a.key) ?? null;
    },

    async setting_set(a) {
      if (a.value) settings.set(a.key, a.value);
      else settings.delete(a.key);
      await emit("setting-changed", { key: a.key, value: a.value ?? null });
      return null;
    },

    async settings_all() {
      return Object.fromEntries(
        SETTING_KEYS.map((key) => [key, settings.get(key) ?? null]),
      );
    },

    async settings_reset() {
      for (const key of SETTING_KEYS)
        if (
          key !== "google_books_key" &&
          key !== "metron_token" &&
          key !== "saved_searches"
        ) {
          settings.delete(key);
          await emit("setting-changed", { key, value: null });
        }
      backupPolicy = { keep: "history", max_bytes: 500_000_000 };
      return null;
    },

    async backup_settings() {
      return { policy: backupPolicy, used_bytes: backupBytes };
    },

    async backup_settings_set(a) {
      backupPolicy = {
        keep: "history",
        ...a.policy,
        max_bytes: a.policy.max_bytes ?? null,
      };
      if (backupPolicy.keep === "latest")
        backupBytes = Math.min(backupBytes, 2_100_000);
      if (backupPolicy.max_bytes !== null)
        backupBytes = Math.min(backupBytes, backupPolicy.max_bytes);
      return { policy: backupPolicy, used_bytes: backupBytes };
    },

    async backup_delete_all() {
      backupBytes = 0;
      return { policy: backupPolicy, used_bytes: backupBytes };
    },

    async open_help(a) {
      window.open(
        a.page === "devices"
          ? "https://github.com/JacksonFergusonDev/parallax/blob/main/docs/device-support.md"
          : "https://github.com/JacksonFergusonDev/parallax/issues/new",
        "_blank",
        "noopener,noreferrer",
      );
      return null;
    },

    async show_folder() {
      return null;
    },

    async reader_settings_get() {
      return readerAppearance;
    },

    async reader_settings_set(a) {
      readerAppearance = { ...readerAppearance, ...a.settings };
      await emit("reader-settings-changed", readerAppearance);
      return null;
    },

    async library_duplicates() {
      const key = (b: Book) => b.title.split(":")[0].toLowerCase();
      const byKey = new Map<string, Book[]>();
      for (const b of books)
        byKey.set(key(b), [...(byKey.get(key(b)) ?? []), b]);
      return [...byKey.values()]
        .filter((g) => g.length > 1)
        .map((g): LibraryDuplicateGroup => ({
          key: g.map((b) => b.id).join("\n"),
          reasons: ["same_title_and_author"],
          members: g.map((b, i) => ({
            book_id: b.id,
            remove: i > 0 && !onDevice.has(b.id),
          })),
        }))
        .filter((g) => !dismissed.has(g.key));
    },

    async device_duplicates() {
      return [];
    },

    async dismiss_duplicates(a) {
      dismissed.add(a.key);
      return null;
    },

    async eject_device() {
      pendingImport.clear();
      return null;
    },

    async cover_colors(a) {
      return a.paths.map((path) => {
        const hex = /fill="#([0-9a-f]{6})"/.exec(decodeURIComponent(path))?.[1];
        if (!hex) return null;
        const n = parseInt(hex, 16);
        return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
      });
    },

    async cover_search() {
      await sleep(600);
      return SAMPLE.slice(0, 6).map(([title, author], i) => {
        // A sharp first result, as a real store's would be.
        const url = coverSvg(title, author, i + 2).replace(
          encodeURIComponent('width="400" height="600">'),
          encodeURIComponent(
            i === 0
              ? 'width="1400" height="2100" viewBox="0 0 400 600">'
              : 'width="400" height="600">',
          ),
        );
        return {
          source: i % 2 ? "Open Library" : "Apple Books",
          url,
          preview_url: url,
        };
      });
    },

    async cover_set_url(a) {
      books = books.map((b) =>
        b.id === a.id
          ? {
              ...b,
              cover: a.url,
              has_cover: true,
              custom_cover: true,
              modified_at: new Date().toISOString(),
            }
          : b,
      );
      return answer(a.id);
    },

    async cover_upscale_available() {
      return true;
    },

    async cover_upscale_tiles(a) {
      return a.ids.length * 12;
    },

    async reader_open(a) {
      const place = a.place
        ? `?place=${encodeURIComponent(JSON.stringify(a.place))}`
        : "";
      window.open(`/reader.html${place}`, `reader-${a.id}`);
      return null;
    },

    async cover_info(a) {
      // About what the real round trip takes, so the UI has to cope.
      await sleep(12);
      const book = books.find((b) => b.id === a.id);
      if (!book?.has_cover) return null;
      // Showcase covers are scans of first editions, shown as sharp.
      if (showcase) return { width: 1400, height: 2100, quality: "excellent" };
      const height = [791, 1420, 2200][a.id % 3];
      return {
        width: Math.round(height * 0.66),
        height: book.cover_upscaled ? 1680 : height,
        quality: book.cover_upscaled
          ? "excellent"
          : height < 1200
            ? "low"
            : height < 1680
              ? "decent"
              : "excellent",
      };
    },

    async cover_upscale_preview(a) {
      const book = books.find((b) => b.id === a.id);
      const detailed = a.detailed === true;
      const cancels = () => upscaleCancels + (detailed ? detailedCancels : 0);
      const before = cancels();
      for (let done = 1; done <= 12; done++) {
        await sleep(detailed ? 600 : 40);
        if (cancels() !== before) throw "cancelled";
        await emit("upscale-progress", {
          id: a.id,
          detailed,
          done,
          total: 12,
        });
      }
      return {
        id: a.id,
        run: detailed ? 2 : 1,
        before: book?.cover ?? "",
        after: book?.cover ?? "",
        before_size: [420, 630],
        after_size: [1120, 1680],
      };
    },

    async cover_upscale_apply(a) {
      books = books.map((b) =>
        b.id === a.id
          ? {
              ...b,
              custom_cover: true,
              cover_upscaled: true,
              modified_at: new Date().toISOString(),
            }
          : b,
      );
      return answer(a.id);
    },

    async cover_upscale_cancel() {
      upscaleCancels++;
      return null;
    },

    async cover_upscale_cancel_detailed() {
      detailedCancels++;
      return null;
    },

    async cover_reset(a) {
      books = books.map((b) =>
        b.id === a.id
          ? { ...b, custom_cover: false, cover_upscaled: false }
          : b,
      );
      return answer(a.id);
    },
  };
  mockIPC(
    async (command, args) => {
      if (command in mocked)
        return mocked[command as Command]!((args ?? {}) as never);
      return dialog(command, (args ?? {}) as Record<string, unknown>);
    },
    { shouldMockEvents: true },
  );
}

/** Stands in for the system's dialogs. Other plugin and event-system calls
 * get null, as the UI doesn't depend on them. */
function dialog(command: string, a: Record<string, unknown>) {
  switch (command) {
    case "plugin:dialog|open": {
      if ((a.options as { directory?: boolean } | undefined)?.directory)
        return "/Users/you/Documents/Highlights";
      if (
        (
          a.options as { filters?: { extensions: string[] }[] } | undefined
        )?.filters?.some((f) => f.extensions.includes("csv"))
      )
        return "/Users/you/Downloads/goodreads_library_export.csv";
      return [
        "/Users/you/Downloads/my_scan_01.epub",
        "/Users/you/Downloads/no_author_notes.epub",
        "/Users/you/Downloads/The Long Way Home.epub",
        "/Users/you/Downloads/broken.epub",
      ];
    }
    case "plugin:dialog|save": {
      return "/Users/you/Documents/Dune highlights.md";
    }
    case "plugin:dialog|message": {
      // ask() resolves true when the returned label matches its OK label.
      const buttons = a.buttons as
        | {
            OkCancelCustom?: [string, string];
            YesNoCancelCustom?: [string, string, string];
          }
        | string
        | undefined;
      if (typeof buttons === "object" && buttons.YesNoCancelCustom) {
        const [first, second, cancel] = buttons.YesNoCancelCustom;
        const choice = window.prompt(
          `${a.message}\n\n1. ${first}\n2. ${second}`,
          "1",
        );
        return choice === "1" ? first : choice === "2" ? second : cancel;
      }
      const ok =
        typeof buttons === "object" && buttons.OkCancelCustom
          ? buttons.OkCancelCustom[0]
          : "Yes";
      return window.confirm(String(a.message ?? "Are you sure?")) ? ok : "No";
    }
    default:
      return null;
  }
}

/** Copies a file's worth of progress. */
async function simulateCopy(
  progress: Channel<Progress> | null | undefined,
  base: { index: number; total: number; file: string },
) {
  for (let bytes = 0; bytes <= 100; bytes += 10) {
    progress?.onmessage({ stage: "copying", ...base, bytes, total_bytes: 100 });
    await sleep(130);
  }
}
