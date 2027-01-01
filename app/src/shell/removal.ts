// Removing books from the library, and from the connected device if you say so.
import { ask, message } from "@tauri-apps/plugin-dialog";
import type { DeviceInfo, OnDevice } from "../api/bindings";
import { booksOnDevice } from "../api/devices";
import { removeBooks } from "../api/library";
import type { PrepareRemoval } from "../bookProgress";
import { brand, isKindle } from "../device";
import type { DeviceChanges } from "./deviceChanges";
import type { DeviceContents } from "./useDeviceContents";
import type { Work } from "./work";

/** How long the question waits to hear which books the device has, in ms. The
 * device does one thing at a time, and some of them take minutes. */
export const PATIENCE = 2000;

const usesDevice = (work: Work | null) =>
  work !== null && work !== "exporting" && work !== "emailing";

/** The device's copies, or null while it's busy with something else. */
async function copiesOn(
  device: DeviceInfo,
  working: Work | null,
): Promise<OnDevice[] | null> {
  if (usesDevice(working)) return null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const busy = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), PATIENCE);
  });
  try {
    return await Promise.race([
      booksOnDevice(device.mount).catch(() => []),
      busy,
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/** Asks which copies to remove. The library's are only removed once the
 * device's are gone. While the device is busy it can't say which books it has,
 * so the question is about the library alone, and says why. */
export function libraryRemoval({
  writable,
  working,
  contents,
  changes,
  onRemoved,
  refresh,
}: {
  /** The connected device, if its books can be changed. */
  writable: DeviceInfo | null;
  working: Work | null;
  contents: DeviceContents;
  changes: DeviceChanges;
  onRemoved: () => void;
  refresh: () => Promise<void>;
}): PrepareRemoval<number> {
  return async (ids) => {
    const target = writable;
    const selectedIds = new Set(ids);
    const copies = target ? await copiesOn(target, working) : [];
    const contentIds =
      target && copies && contents.isConnected(target)
        ? [
            ...new Set(
              copies
                .filter((copy) => selectedIds.has(copy.book_id))
                .map((copy) => copy.content_id),
            ),
          ]
        : [];
    const count = contentIds.length;
    const question = `Remove ${ids.length} ${ids.length === 1 ? "book" : "books"} from your library?`;
    const options = { title: "Remove from library", kind: "warning" } as const;

    const device = brand(target);
    const unchecked = `Parallax is still using your ${device}, so it can't check for copies there, and any it has will stay. To remove those too, cancel and try again once your ${device} isn't busy.`;

    let koboCount = 0;
    if (count) {
      const libraryOnly = "Library Only";
      const both = `Library and ${brand(target)}`;
      const answer = await message(
        `${question} ${count === 1 ? "One selected book has a copy" : `${count} selected books have copies`} on your ${brand(target)}. Removing it there also removes the reading progress and highlights stored there.`,
        {
          ...options,
          buttons: { yes: libraryOnly, no: both, cancel: "Cancel" },
        },
      );
      if (answer === both) koboCount = count;
      else if (answer !== libraryOnly) return null;
    } else if (
      !(await ask(copies ? question : `${question} ${unchecked}`, {
        ...options,
        okLabel: "Remove",
        cancelLabel: "Cancel",
      }))
    ) {
      return null;
    }
    const total = ids.length + koboCount;
    return {
      starting: koboCount
        ? isKindle(target)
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
