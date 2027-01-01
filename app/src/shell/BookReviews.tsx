// The windows that go through library books to decide something about each:
// ones just added, details and covers found for them, and duplicates.
import type { DeviceInfo, Sent } from "../api/bindings";
import { dismissDuplicates } from "../api/upkeep";
import type { PrepareRemoval } from "../bookProgress";
import { DuplicateReview } from "../components/DuplicateReview";
import { EnhanceReview } from "../components/EnhanceReview";
import { ImportReview } from "../components/ImportReview";
import type { DeviceChanges } from "./deviceChanges";
import type { DeviceContents } from "./useDeviceContents";
import type { DialogState } from "./useDialogs";
import type { Library } from "./useLibrary";
import type { ReviewQueue } from "./useReviewQueue";
import type { Transfers } from "./useTransferProgress";

interface Props {
  dialogs: DialogState;
  library: Library;
  reviews: ReviewQueue;
  device: DeviceInfo | null;
  /** The connected device, if books can be sent to it. */
  writable: DeviceInfo | null;
  contents: DeviceContents;
  changes: DeviceChanges;
  transfers: Transfers;
  canUpscale: boolean;
  prepareRemove: PrepareRemoval<number>;
  onSend: (ids: number[]) => Promise<Sent | null>;
  /** Books were fixed: everything showing them should catch up. */
  onFixed: () => void;
  /** Any open edit form should load again. */
  onEnhanced: () => void;
}

export function BookReviews({
  dialogs: { open, close },
  library: { books, refresh, replace },
  reviews,
  device,
  writable,
  contents: { onDevice, refreshCopies, touch },
  changes,
  transfers,
  canUpscale,
  prepareRemove,
  onSend,
  onFixed,
  onEnhanced,
}: Props) {
  return (
    <>
      {open.fixing && (
        <ImportReview
          batch={open.fixing.batch}
          purpose={open.fixing.purpose}
          books={new Map(books.map((b) => [b.id, b]))}
          mount={device?.mount ?? null}
          canUpscale={canUpscale}
          onKobo={(id) => onDevice.has(id)}
          kobo={null}
          statuses={transfers.statuses}
          batchTransfer={null}
          prepareRemove={prepareRemove}
          onChanged={onFixed}
          onClose={() => close("fixing")}
        />
      )}
      {open.enhancing && (
        <EnhanceReview
          ids={open.enhancing}
          mount={device?.mount ?? null}
          onApplied={(updated) => {
            replace(updated);
            onEnhanced();
          }}
          kobo={
            device
              ? {
                  isOnKobo: (id) => onDevice.has(id),
                  update: async (ids) => {
                    const outcomes = await changes.update(device, ids);
                    await refreshCopies(device);
                    touch();
                    const failed = outcomes.find((o) => "Err" in o.result);
                    if (failed && "Err" in failed.result)
                      throw new Error(failed.result.Err);
                  },
                }
              : undefined
          }
          onClose={() => close("enhancing")}
        />
      )}
      {reviews.current && (
        <ImportReview
          key={reviews.current.ids.join()}
          batch={reviews.current}
          books={new Map(books.map((b) => [b.id, b]))}
          mount={device?.mount ?? null}
          canUpscale={canUpscale}
          onKobo={(id) => onDevice.has(id)}
          kobo={writable ? { name: writable.model, send: onSend } : null}
          statuses={transfers.statuses}
          batchTransfer={transfers.batch}
          prepareRemove={prepareRemove}
          onChanged={onFixed}
          onClose={reviews.next}
        />
      )}
      {open.duplicates && (
        <DuplicateReview
          place="library"
          groups={open.duplicates}
          prepareRemove={(ids) => prepareRemove(ids.map(Number))}
          dismiss={(key) => dismissDuplicates(key, null)}
          onChanged={refresh}
          onClose={() => close("duplicates")}
        />
      )}
    </>
  );
}
