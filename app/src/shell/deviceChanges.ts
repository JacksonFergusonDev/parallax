// Changes to books on the connected device, noting what each did so that the
// library shows it. Used by the library, the device's own view and the reviews.
import type { BookId, ContentId, DeviceInfo, Progress } from "../api/bindings";
import { ejectDevice, removeFromDevice } from "../api/devices";
import type { ReportBookProgress } from "../api/ipc";
import { updateBooks } from "../api/transfers";
import { brand, isKindle } from "../device";
import type { Notify } from "./notice";
import type { DeviceContents } from "./useDeviceContents";
import type { Transfers } from "./useTransferProgress";
import type { SetWork } from "./work";

export function deviceChanges({
  device,
  disconnect,
  contents,
  transfers,
  setWorking,
  notify,
}: {
  device: DeviceInfo | null;
  disconnect: () => void;
  contents: DeviceContents;
  transfers: Transfers;
  setWorking: SetWork;
  notify: Notify;
}) {
  const update = async (
    target: DeviceInfo,
    ids: BookId[],
    report?: (p: Progress) => void,
  ) => {
    const outcomes = await updateBooks(target.mount, ids, report);
    contents.markUpdated(
      target,
      outcomes.flatMap(({ book_id, result }) =>
        book_id !== null && "Ok" in result ? [book_id] : [],
      ),
    );
    return outcomes;
  };

  const remove = async (
    target: DeviceInfo,
    contentIds: ContentId[],
    report?: ReportBookProgress,
  ) => {
    try {
      const outcomes = await removeFromDevice(
        target.mount,
        contentIds,
        report,
        target.serial,
      );
      const succeeded = outcomes.filter(({ result }) => "Ok" in result);
      const removed = succeeded.flatMap(({ book_id }) =>
        book_id == null ? [] : [book_id],
      );
      contents.markRemoved(target, removed);
      if (succeeded.length && contents.isConnected(target)) {
        notify({
          kind: "info",
          text: `Removed ${succeeded.length} ${succeeded.length === 1 ? "book" : "books"} from your ${brand(target)}. Eject to let it refresh its library.`,
        });
      }
      if (removed.length && contents.isConnected(target))
        transfers.forget(removed);
      return outcomes;
    } finally {
      await contents.refreshCopies(target);
      if (contents.isConnected(target)) contents.touch();
    }
  };

  /** It's been ejected; `text` says what to do next. */
  const ejected = (text: string) => {
    disconnect();
    contents.clearChanges();
    transfers.clear();
    notify({ kind: "info", text });
  };

  const eject = async () => {
    if (!device) return;
    setWorking("ejecting");
    try {
      await ejectDevice(device.mount);
      ejected(
        isKindle(device)
          ? "Ejected. You can unplug your Kindle."
          : "Ejected. Unplug your Kobo to let it refresh its library.",
      );
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    } finally {
      setWorking(null);
    }
  };

  return { update, remove, eject, ejected };
}

export type DeviceChanges = ReturnType<typeof deviceChanges>;
