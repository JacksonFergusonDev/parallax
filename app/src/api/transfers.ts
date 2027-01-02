// Copying books between the library and devices.
import type { BookId, ContentId, DeviceAddress, Progress } from "./bindings";
import { deviceTag, write } from "./cached";
import { call, progressArgs, type ReportBookProgress } from "./ipc";

export const comicTransferEstimate = (mount: DeviceAddress, ids: BookId[]) =>
  call("comic_transfer_estimate", { mount, ids });
export const sendBooks = (
  mount: DeviceAddress,
  ids: BookId[],
  collection: string | null = null,
  report?: (p: Progress) => void,
) =>
  write("send_books", { mount, ids, collection, ...progressArgs(report) }, [
    deviceTag(mount),
  ]);
export const updateBooks = (
  mount: DeviceAddress,
  ids: BookId[],
  report?: (p: Progress) => void,
) =>
  write("update_books", { mount, ids, ...progressArgs(report) }, [
    deviceTag(mount),
  ]);
/** Adds books from the device to the library; all of them when `contentIds` is null. */
export const importFromDevice = (
  mount: DeviceAddress,
  contentIds: ContentId[] | null,
  report?: ReportBookProgress,
) =>
  // Reads the device only, but adds library books and device-copy links.
  write("import_from_device", { mount, contentIds, ...progressArgs(report) }, [
    "library",
    "plans",
    deviceTag(mount),
  ]);
/** Emails library books to the Kindle address in Settings. */
export const emailToKindle = (ids: BookId[], report?: (p: Progress) => void) =>
  call("kindle_email_send", {
    ids,
    ...progressArgs(report),
  });
