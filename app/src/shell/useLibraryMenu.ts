// What the menu bar's items do in the library window, and which apply now. The
// connected device's own are in DeviceView.
import { duringSetup, sortCommands, useMenuCommands } from "../menu";
import type { ShowDialog } from "./useDialogs";
import { LIBRARY_KEYS, type LibraryView } from "./useLibraryView";
import type { MainView } from "./useMainView";

/** What the menu, the toolbars and Library tools can set off. */
export interface LibraryActions {
  addFiles: () => void;
  addComicFolder: () => void;
  focusSearch: () => void;
  searchInside: () => void;
  exportBooks: () => void;
  enhance: () => void;
  findDuplicates: () => void;
  remove: () => void;
  send: () => void;
  update: () => void;
  eject: () => void;
}

export function useLibraryMenu({
  actions,
  show,
  view,
  layout,
  setup,
  books,
  selected,
  connected,
  canSend,
  canUpdate,
  busy,
}: {
  actions: LibraryActions;
  show: ShowDialog;
  view: MainView;
  layout: LibraryView["layout"];
  setup: { open: boolean; show: () => void };
  /** How many books are in the library, and how many of those are selected. */
  books: number;
  selected: number;
  /** A device is connected, and has somewhere to send or update what's
   * selected. */
  connected: boolean;
  canSend: boolean;
  canUpdate: boolean;
  busy: boolean;
}) {
  const { mode, setMode, sort, setSort } = layout;
  /** Runs `run` in the library view, where its results show. */
  const fromLibrary = (run: () => void) => () => {
    view.show("library");
    run();
  };
  const reading = (source: MainView["readingSource"]) => ({
    run: () => {
      view.show("reading");
      view.setReadingSource(source);
    },
    checked: view.active === "reading" && view.readingSource === source,
  });
  const inLibrary = view.active === "library";
  const commands = {
    "help.welcome": { run: setup.show, enabled: !setup.open },
    "file.add": { run: actions.addFiles },
    "file.calibre": { run: () => show("calibre") },
    "file.goodreads": { run: () => show("goodreads") },
    "file.export": {
      run: fromLibrary(actions.exportBooks),
      enabled: books > 0 && !busy,
    },
    "edit.find": { run: actions.focusSearch },
    "edit.findInside": { run: actions.searchInside },
    "view.library": { run: () => view.show("library"), checked: inLibrary },
    "view.device": {
      run: () => view.show("device"),
      enabled: connected,
      checked: view.active === "device",
    },
    "view.reading": reading("kobo"),
    "view.goodreads": reading("goodreads"),
    ...(inLibrary && {
      "view.grid": { run: () => setMode("grid"), checked: mode === "grid" },
      "view.list": { run: () => setMode("list"), checked: mode === "list" },
      ...sortCommands(sort, setSort, LIBRARY_KEYS),
    }),
    "library.tune_up": {
      run: fromLibrary(() => show("tuningUp")),
      enabled: books > 0 && !busy,
    },
    "library.enhance": {
      run: fromLibrary(actions.enhance),
      enabled: books > 0,
    },
    "library.duplicates": {
      run: fromLibrary(actions.findDuplicates),
      enabled: books > 1,
    },
    "library.check": { run: () => show("checking"), enabled: books > 0 },
    "library.tidy": { run: () => show("tidyingGenres"), enabled: books > 0 },
    "library.remove": {
      run: actions.remove,
      enabled: inLibrary && selected > 0 && !busy,
    },
    "library.revert": {
      run: () => show("reverting", "library"),
      enabled: !busy,
    },
    "kobo.send": { run: actions.send, enabled: canSend && !busy },
    "kobo.update": { run: actions.update, enabled: canUpdate && !busy },
    "kobo.eject": { run: actions.eject, enabled: connected && !busy },
  };
  useMenuCommands(setup.open ? duringSetup(commands) : commands);
}
