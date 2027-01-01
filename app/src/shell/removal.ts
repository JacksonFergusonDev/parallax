// Removing books from the library, and from the connected device if you say so.
import { ask, message } from "@tauri-apps/plugin-dialog";
import type { DeviceInfo } from "../api/bindings";
import { booksOnDevice } from "../api/devices";
import { removeBooks } from "../api/library";
import type { PrepareRemoval } from "../bookProgress";
import { brand, isKindle } from "../device";
import type { DeviceChanges } from "./deviceChanges";
import type { DeviceContents } from "./useDeviceContents";

/** Asks which copies to remove. The library's are only removed once the
 * device's are gone. */
export function libraryRemoval({
  writable,
  contents,
  changes,
  onRemoved,
  refresh,
}: {
  /** The connected device, if its books can be changed. */
  writable: DeviceInfo | null;
  contents: DeviceContents;
  changes: DeviceChanges;
  onRemoved: () => void;
  refresh: () => Promise<void>;
}): PrepareRemoval<number> {
  return async (ids) => {
    const target = writable;
    const selectedIds = new Set(ids);
    const copies = target
      ? await booksOnDevice(target.mount).catch(() => [])
      : [];
    const contentIds =
      target && contents.isConnected(target)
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
      !(await ask(question, {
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
