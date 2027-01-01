// The reader's whole view of the app. The window's label picks the book in
// Rust, so nothing here can ask for another one.
import type { BookLoader } from "foliate-js/epub.js";
import type * as app from "../api/bindings";
import type { HighlightColor, ReaderSettings } from "../api/bindings";
import { call } from "../api/ipc";
import { appTheme, type AppTheme } from "../design/theme";

export const DEFAULT_SETTINGS: ReaderSettings = {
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

/** A highlight as the reader makes it. */
export type HighlightDraft = Required<app.HighlightDraft>;

export interface Highlight extends HighlightDraft {
  id: number;
  createdAt: string;
  updatedAt: string;
}

export type DeviceHighlight = HighlightDraft & { source: "kobo" };
export type ReadHighlight = Highlight | DeviceHighlight;

export type OpenedBook = Omit<app.ReaderBook, "app_theme"> & {
  appTheme: AppTheme;
};

export const openedBook = async (): Promise<OpenedBook> => {
  const { app_theme, ...book } = await call("reader_book", {
    speechAvailable: Boolean(window.speechSynthesis),
  });
  return {
    ...book,
    settings: { ...DEFAULT_SETTINGS, ...book.settings },
    appTheme: appTheme(app_theme),
  };
};

/** What the app sends an open reader when Settings change. */
export interface SettingsPush {
  settings?: ReaderSettings;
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

export const savePosition = (position: app.ReaderPosition) =>
  call("reader_save_position", { position });

/** Sends the latest position, one at a time, skipping any overtaken. */
export function saveLatestPosition() {
  let waiting: app.ReaderPosition | null = null;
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
  return (position: app.ReaderPosition) => {
    waiting = position;
    if (!saving) void flush();
  };
}

export const saveSettings = (settings: ReaderSettings) =>
  call("reader_save_settings", { settings });

const COLORS: HighlightColor[] = ["yellow", "green", "blue", "pink"];

const fromStored = ({
  created_at,
  updated_at,
  color,
  ...rest
}: app.ReaderHighlight): Highlight => ({
  ...rest,
  color: COLORS.includes(color as HighlightColor)
    ? (color as HighlightColor)
    : "yellow",
  createdAt: created_at,
  updatedAt: updated_at,
});

const storedHighlights = () => call("reader_highlights");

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
) => fromStored(await call("reader_save_highlight", { id, highlight }));

export const deleteHighlight = (id: number) =>
  call("reader_delete_highlight", { id });

/** Looks up a word or short phrase in the bundled offline English dictionary. */
export const defineWord = (query: string) => call("reader_define", { query });

/** The reader window can only request raster pages from its own comic. */
export const comicPage = async (index: number) =>
  new Blob([await call("reader_entry", { name: `comic-page/${index}` })]);

/** Feeds the engine one file at a time, as it asks for them. */
export function bookLoader(entries: OpenedBook["entries"]): BookLoader {
  const sizes = new Map(entries.map(({ name, size }) => [name, size]));
  const bytes = (name: string) => call("reader_entry", { name });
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
