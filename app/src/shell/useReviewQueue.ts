// Looking over books that were just added. A few open a review each, one after
// another; for a lot at once it's offered in the footer instead.
import { useCallback, useEffect, useRef, useState } from "react";
import type { BookId, DeviceInfo } from "../api/bindings";
import { reviewBooks } from "../api/imports";
import { getSetting } from "../api/settings";
import { REVIEW_SETTING } from "../components/ImportReview";
import {
  anyBetterCover,
  flaggedCount,
  needsReview,
  sendableIds,
  type FailedFile,
  type ReviewBatch,
} from "../importReview";
import type { Notify } from "./notice";

const none = new Set<BookId>();

/** `writable` is the connected device, if books can be sent to it. */
export function useReviewQueue(writable: DeviceInfo | null, notify: Notify) {
  /** Added books waiting for review; the first one is open. */
  const [reviews, setReviews] = useState<ReviewBatch[]>([]);
  /** Too many books to open a review for: it's offered instead. */
  const [offer, setOffer] = useState<ReviewBatch | null>(null);
  const sendTo = useRef(writable);
  useEffect(() => {
    sendTo.current = writable;
  });

  /** Looks over new books and raises what's worth fixing, if anything. */
  const add = useCallback(
    async (
      ids: BookId[],
      failed: FailedFile[],
      from: "files" | "calibre" | "kobo" = "files",
    ) => {
      if (ids.length === 0 && failed.length === 0) return;
      try {
        if ((await getSetting(REVIEW_SETTING)) === "off") return;
        const found = await reviewBooks(ids);
        const review = { ...found, bulk: found.bulk || from === "calibre" };
        const added = { ids, failed, review, fromKobo: from === "kobo" };
        const offerSending =
          sendTo.current !== null &&
          sendableIds(added, none, () => false).length > 0;
        if (review.bulk) {
          if (flaggedCount(added) > 0) setOffer(added);
        } else if (
          needsReview(added) ||
          offerSending ||
          (await anyBetterCover(review))
        ) {
          setReviews((queue) => [...queue, added]);
        }
      } catch (e) {
        notify({
          kind: "error",
          text: `Couldn't check the new books: ${String(e)}`,
        });
      }
    },
    [notify],
  );

  return {
    /** The review that's open. */
    current: reviews[0] as ReviewBatch | undefined,
    offer,
    add,
    /** Closes the open review, and opens the next one waiting. */
    next: () => setReviews((queue) => queue.slice(1)),
    acceptOffer: () => {
      if (offer) setReviews((queue) => [...queue, offer]);
      setOffer(null);
    },
    declineOffer: () => setOffer(null),
  };
}

export type ReviewQueue = ReturnType<typeof useReviewQueue>;
