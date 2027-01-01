// The reader's whole view of the app. The window's label picks the book in
// Rust, so nothing here can ask for another one.
import { invoke } from "@tauri-apps/api/core";
import type { BookLoader } from "foliate-js/epub.js";
import { appTheme, type AppTheme } from "../design/theme";

export type Theme = "auto" | Exclude<AppTheme, "system">;

export type Flow = "paginated" | "scrolled";
export type Measure = "narrow" | "medium" | "wide";
export type Spread = "auto" | "single";
export type Spacing = "book" | "relaxed" | "loose";

export interface Settings {
  fontSize: number;
  theme: Theme;
  flow: Flow;
  /** How long a line may get. */
  width: Measure;
  margins: Measure;
  spread: Spread;
  spacing: Spacing;
  /** Read-aloud speed, as a percent of normal. */
  speechRate: number;
  /** The system voice's URI; null for the default voice. */
  voice: string | null;
}

export const DEFAULT_SETTINGS: Settings = {
  fontSize: 100,
  theme: "auto",
  flow: "paginated",
  width: "medium",
  margins: "medium",
  spread: "auto",
  spacing: "book",
  speechRate: 100,
  voice: null,
};

export type HighlightColor = "yellow" | "green" | "blue" | "pink";

/** A highlight as the reader makes it. */
export interface HighlightDraft {
  cfi: string;
  href: string;
  fraction: number;
  text: string;
  note: string | null;
  color: HighlightColor;
}

export interface Highlight extends HighlightDraft {
  id: number;
  createdAt: string;
  updatedAt: string;
}

export type DeviceHighlight = HighlightDraft & { source: "kobo" };
export type ReadHighlight = Highlight | DeviceHighlight;

export interface Position {
  href: string;
  cfi: string;
  fraction: number;
  quote: string | null;
}

/** Somewhere to open a book. The reader takes the first that works: the CFI,
 * then the quote within `href`, then the fraction of the whole book, then the
 * start of `href`. In a comic, `href` is a `comic-page/N`. */
export interface ReaderPlace {
  href: string;
  cfi?: string;
  quote?: string;
  fraction?: number;
}

export interface ComicBook {
  direction: "ltr" | "rtl";
  cover: number;
  pages: { width: number; height: number }[];
  chapters: { page: number; title: string }[];
}

export interface SectionExtent {
  href: string;
  words: number;
  is_image_page: boolean;
  linear: boolean;
}

export type PartOfSpeech = "noun" | "verb" | "adjective" | "adverb";

export interface DictionarySense {
  definition: string;
  examples: string[];
  synonyms: string[];
}

export interface DictionaryPosGroup {
  partOfSpeech: PartOfSpeech;
  senses: DictionarySense[];
}

export interface DictionaryEntry {
  lemma: string;
  displayLemma: string;
  groups: DictionaryPosGroup[];
}

export interface DictionaryLookup {
  query: string;
  matched: string;
  entries: DictionaryEntry[];
}

export interface OpenedBook {
  title: string;
  entries: { name: string; size: number }[];
  sections?: SectionExtent[];
  comic?: ComicBook;
  position: Position | null;
  /** Where the window was asked to open, ahead of `position`. */
  place?: ReaderPlace;
  settings: Settings;
  appTheme: AppTheme;
}

export const openedBook = async (): Promise<OpenedBook> => {
  const { app_theme, ...book } = await invoke<
    Omit<OpenedBook, "appTheme"> & { app_theme?: string }
  >("reader_book", { speechAvailable: Boolean(window.speechSynthesis) });
  return {
    ...book,
    settings: { ...DEFAULT_SETTINGS, ...book.settings },
    appTheme: appTheme(app_theme),
  };
};

/** What the app sends an open reader when Settings change. */
export interface SettingsPush {
  settings?: Settings;
  appTheme?: string;
}

/** The menu bar commands a reader runs; see `COMMANDS` in reader_events.rs. */
export type MenuCommand =
  | "edit.find"
  | "book.larger"
  | "book.smaller"
  | "book.contents"
  | "book.notes"
  | "book.listen"
  | "book.back"
  | "book.forward";

/** Calls `handler` with each menu command the app sends this window. */
export function onMenuCommand(handler: (command: MenuCommand) => void) {
  window.addEventListener("parallax-command", (event) =>
    handler((event as CustomEvent<MenuCommand>).detail),
  );
}

/** Calls `handler` with each change the app sends this window. */
export function onSettingsPush(handler: (push: SettingsPush) => void) {
  window.addEventListener("parallax-settings", (event) =>
    handler((event as CustomEvent<SettingsPush>).detail ?? {}),
  );
}

export const savePosition = (position: Position) =>
  invoke<void>("reader_save_position", { position });

/** Sends the latest position, one at a time, skipping any overtaken. */
export function saveLatestPosition() {
  let waiting: Position | null = null;
  let saving = false;
  const flush = async () => {
    saving = true;
    while (waiting) {
      const position = waiting;
      waiting = null;
      await savePosition(position).catch(console.error);
    }
    saving = false;
  };
  return (position: Position) => {
    waiting = position;
    if (!saving) void flush();
  };
}

export const saveSettings = (settings: Settings) =>
  invoke<void>("reader_save_settings", { settings });

interface StoredHighlight extends Omit<HighlightDraft, "color"> {
  id: number;
  color: string;
  created_at: string;
  updated_at: string;
}

const COLORS: HighlightColor[] = ["yellow", "green", "blue", "pink"];

const fromStored = ({
  created_at,
  updated_at,
  color,
  ...rest
}: StoredHighlight): Highlight => ({
  ...rest,
  color: COLORS.includes(color as HighlightColor)
    ? (color as HighlightColor)
    : "yellow",
  createdAt: created_at,
  updatedAt: updated_at,
});

type StoredDeviceHighlight = Omit<HighlightDraft, "color">;

const storedHighlights = () =>
  invoke<(StoredHighlight | StoredDeviceHighlight)[]>("reader_highlights");

export const highlights = async () =>
  (await storedHighlights()).filter((entry) => "id" in entry).map(fromStored);

export const readerHighlights = async (): Promise<ReadHighlight[]> =>
  (await storedHighlights()).map((entry) =>
    "id" in entry
      ? fromStored(entry)
      : { ...entry, source: "kobo", color: "yellow" },
  );

/** Adds `highlight`, or with `id` changes that one. */
export const saveHighlight = async (
  highlight: HighlightDraft,
  id: number | null = null,
) =>
  fromStored(
    await invoke<StoredHighlight>("reader_save_highlight", { id, highlight }),
  );

export const deleteHighlight = (id: number) =>
  invoke<void>("reader_delete_highlight", { id });

/** Looks up a word or short phrase in the bundled offline English dictionary. */
export const defineWord = (query: string) =>
  invoke<DictionaryLookup | null>("reader_define", { query });

/** The reader window can only request raster pages from its own comic. */
export const comicPage = async (index: number) =>
  new Blob([
    await invoke<ArrayBuffer>("reader_entry", { name: `comic-page/${index}` }),
  ]);

/** Feeds the engine one file at a time, as it asks for them. */
export function bookLoader(entries: OpenedBook["entries"]): BookLoader {
  const sizes = new Map(entries.map(({ name, size }) => [name, size]));
  const bytes = (name: string) => invoke<ArrayBuffer>("reader_entry", { name });
  const decoder = new TextDecoder();
  return {
    entries: entries.map(({ name }) => ({ filename: name })),
    getSize: (name) => sizes.get(name) ?? 0,
    loadText: async (name) =>
      sizes.has(name) ? decoder.decode(await bytes(name)) : null,
    loadBlob: async (name, type) =>
      sizes.has(name) ? new Blob([await bytes(name)], { type }) : null,
  };
}
