// Checking and tidying the library: repairs, duplicates and genres.
import type {
  Accepted,
  BookId,
  DeviceAddress,
  ImportProgress,
  TidyChoice,
} from "./bindings";
import { deviceTag, read, write } from "./cached";
import { call, on } from "./ipc";

export const libraryCheck = () => read("library_check", {}, ["library"]);
export const onCheckProgress = (handler: (p: ImportProgress) => void) =>
  on("check-progress", handler);
export const repairBooks = (ids: BookId[]) =>
  write("library_repair", { ids }, ["library", "plans"]);
/** Saves a snapshot, then makes the fixes that need no lookup. Gives the
 * number of books repaired, and whose genres were tidied. */
export const tuneUpStart = () =>
  write("tune_up_start", {}, ["library", "plans"]);
/** Saves metadata under the snapshot `tuneUpStart` made (or creates it if
 * `snapshot` is true). */
export const tuneUpSave = (accepted: Accepted[], snapshot = false) =>
  write("tune_up_save", { accepted, snapshot }, ["library", "plans"]);
export const libraryDuplicates = () =>
  read("library_duplicates", {}, ["library"]);
export const deviceDuplicates = (mount: DeviceAddress) =>
  read("device_duplicates", { mount }, [deviceTag(mount)]);
/** Hides a group from review; `mount` for groups on a device. */
export const dismissDuplicates = (key: string, mount: DeviceAddress | null) =>
  write("dismiss_duplicates", { key, mount }, [
    "library",
    ...(mount ? [deviceTag(mount)] : []),
  ]);
export const genresPlan = (mount: DeviceAddress | null) =>
  call("genres_plan", { mount });
export const genresApply = (mount: DeviceAddress | null, choice: TidyChoice) =>
  write("genres_apply", { mount, choice }, [
    "library",
    "plans",
    ...(mount ? [deviceTag(mount)] : []),
  ]);
