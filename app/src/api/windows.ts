// The app's windows.
import type { BookId, ReaderPlace } from "./bindings";
import { call } from "./ipc";

/** Shows the window this runs in, once it has something to show. */
export const showWindow = () => call("show_window");
/** Opens a Help page in the browser, as the Help menu does. */
export const openHelp = (page: "devices" | "issue" | "releases") =>
  call("open_help", { page });

/** Opens the book in its own reader window, or brings that window forward. */
export const openReader = (id: BookId, place?: ReaderPlace) =>
  call("reader_open", { id, place });
