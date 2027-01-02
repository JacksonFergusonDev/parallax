// Removing books from the library, and from the connected device if you say so.
import { ask, message } from "@tauri-apps/plugin-dialog";
import type { BookId, DeviceInfo, OnDevice } from "../api/bindings";
import { booksOnDevice, knownBooksOnDevice } from "../api/devices";
import { removeBooks } from "../api/library";
import type { PrepareRemoval } from "../bookProgress";
import { brand, isKindle } from "../device";
import type { DeviceChanges } from "./deviceChanges";
import type { DeviceContents } from "./useDeviceContents";
import type { Transfers } from "./useTransferProgress";
import type { Work } from "./work";

/** How long the question waits to hear which books the device has, in ms. The
 * device does one thing at a time, and some of them take minutes. */
export const PATIENCE = 2000;

/** The device's copies, or null if it can't be read or is slow to answer. */
async function readCopies(device: DeviceInfo): Promise<OnDevice[] | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const slow = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), PATIENCE);
  });
  try {
    return await Promise.race([
      booksOnDevice(device.mount).catch(() => null),
      slow,
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/** Says what isn't known. Without other copies to offer, the question is about
 * the library alone, so it also says how to remove these. */
function unchecked(unsure: number, known: number, device: string, of = 0) {
  if (known)
    return unsure === 1
      ? "Parallax couldn't check whether 1 other book has a copy there. If it does, that copy will stay."
      : `Parallax couldn't check whether ${unsure} other books have copies there. Any they have will stay.`;
  const which =
    of === 1
      ? "it has a copy"
      : unsure === of
        ? "they have copies"
        : unsure === 1
          ? "1 of them has a copy"
          : `${unsure} of them have copies`;
  return `Parallax couldn't check whether ${which} on your ${device}. Any copy there will stay. To remove it too, cancel and try again later.`;
}

/** Asks which copies to remove. The library's are only removed once the
 * device's are gone. Offers the copies known of, and says so when there may be
 * others. */
export function libraryRemoval({
  writable,
  working,
  contents,
  transfers,
  changes,
  onRemoved,
  refresh,
}: {
  /** The connected device, if its books can be changed. */
  writable: DeviceInfo | null;
  working: Work | null;
  contents: DeviceContents;
  transfers: Transfers;
  changes: DeviceChanges;
  onRemoved: () => void;
  refresh: () => Promise<void>;
}): PrepareRemoval<BookId> {
  return async (ids) => {
    const target = writable;
    // Books on their way to the device hold it until they're all there, so this
    // goes by what it had before then.
    const transferring = working === "sending" || working === "updating";
    const read = target && !transferring ? await readCopies(target) : null;
    const reachable = target !== null && contents.isConnected(target);
    // Not just one for each book: it can have several copies there. Without a
    // current list, the library still shows copies it read earlier, but others
    // may have come since.
    const current =
      read ?? (reachable ? knownBooksOnDevice(target.mount) : undefined);
    const copies = reachable
      ? (current ?? [...contents.onDevice.values()])
      : [];
    const selected = new Set(ids);
    const copied = new Set(copies.map((copy) => copy.book_id));
    const mayHaveLanded = (id: BookId) => {
      const status = transfers.statuses[id];
      return status !== undefined && status.stage !== "failed";
    };
    /** Books the device may have without our knowing. */
    const unsure =
      !reachable || read
        ? 0
        : ids.filter((id) => !copied.has(id) && (!current || mayHaveLanded(id)))
            .length;
    const contentIds = [
      ...new Set(
        copies
          .filter((copy) => selected.has(copy.book_id))
          .map((copy) => copy.content_id),
      ),
    ];
    const count = contentIds.length;
    const question = `Remove ${ids.length} ${ids.length === 1 ? "book" : "books"} from your library?`;
    const options = { title: "Remove from library", kind: "warning" } as const;

    let koboCount = 0;
    if (count) {
      const libraryOnly = "Library Only";
      const both = `Library and ${brand(target)}`;
      const answer = await message(
        `${question} ${count === 1 ? "One selected book has a copy" : `${count} selected books have copies`} on your ${brand(target)}. Removing it there also removes the reading progress and highlights stored there.${unsure ? ` ${unchecked(unsure, count, brand(target))}` : ""}`,
        {
          ...options,
          buttons: { yes: libraryOnly, no: both, cancel: "Cancel" },
        },
      );
      if (answer === both) koboCount = count;
      else if (answer !== libraryOnly) return null;
    } else if (
      !(await ask(
        unsure
          ? `${question} ${unchecked(unsure, count, brand(target), ids.length)}`
          : question,
        {
          ...options,
          okLabel: "Remove",
          cancelLabel: "Cancel",
        },
      ))
    ) {
      return null;
    }
    const total = ids.length + koboCount;
    return {
      starting: koboCount
        ? transferring
          ? `Waiting for your ${brand(target)}…`
          : isKindle(target)
            ? "Removing from Kindle…"
            : "Backing up Kobo…"
        : "Saving a library snapshot…",
      run: async (report) => {
        try {
          if (target && koboCount) {
            if (!contents.isConnected(target)) {
              throw new Error(
                `The ${brand(target)} connection changed. Confirm the removal again.`,
              );
            }
            const outcomes = await changes.remove(
              target,
              contentIds,
              (progress) => report({ ...progress, total }),
            );
            const failure = outcomes.find((outcome) => "Err" in outcome.result);
            if (failure && "Err" in failure.result) {
              throw new Error(
                `Could not remove every selected copy from your ${brand(target)}. Your library books were kept. ${failure.result.Err}`,
              );
            }
          }
          await removeBooks(ids, (progress) =>
            report({
              ...progress,
              total,
              completed: koboCount + progress.completed,
            }),
          );
          onRemoved();
        } finally {
          await refresh();
        }
      },
    };
  };
}
