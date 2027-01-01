// Your Goodreads export, kept beside the library.
import type { GoodreadsEdit, GoodreadsResolutions } from "./bindings";
import { peek, read, readCurrent, write } from "./cached";
import { call } from "./ipc";

export const goodreadsPlan = (path: string) => call("goodreads_plan", { path });
export const goodreadsImport = (
  path: string,
  resolutions: GoodreadsResolutions,
) => write("goodreads_import", { path, resolutions }, ["goodreads"]);
/** Library book ids on your saved Goodreads shelves. */
export const goodreadsMatches = () =>
  readCurrent("goodreads_matches", {}, ["library", "goodreads"]);
export const goodreadsEdit = (goodreadsId: string, edit: GoodreadsEdit) =>
  write("goodreads_edit", { goodreadsId, edit }, ["goodreads"]);
export const goodreadsInsights = () =>
  read("goodreads_insights", {}, ["library", "goodreads"]);
/** Insights already loaded, or undefined when they aren't yet. */
export const peekGoodreadsInsights = () => peek("goodreads_insights", {});
