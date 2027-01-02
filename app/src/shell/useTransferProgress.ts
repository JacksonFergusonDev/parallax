// How far books being sent, updated or emailed have got, one batch at a time.
import { useCallback, useState } from "react";
import type { BookId, Progress, SendOutcome, Sent } from "../api/bindings";
import { applyProgress, type SendStatus } from "../library";
import {
  TransferEstimate,
  type BatchTransferProgress,
} from "../transferEstimate";

/** A transfer that doesn't add books to collections. */
export const unfiled = (outcomes: SendOutcome[]): Sent => ({
  outcomes,
  filing_error: null,
});

export function useTransferProgress() {
  /** By library id. Kept after the batch, to say what was sent and why not. */
  const [statuses, setStatuses] = useState<Record<BookId, SendStatus>>({});
  const [batch, setBatch] = useState<BatchTransferProgress | null>(null);

  const run = useCallback(
    async (
      ids: BookId[],
      action: (report: (p: Progress) => void) => Promise<Sent>,
    ) => {
      const estimate = new TransferEstimate(ids.length);
      setBatch(estimate.initial());
      setStatuses(
        Object.fromEntries(ids.map((id) => [id, { stage: "queued" }])),
      );
      let active = true;
      try {
        const sent = await action((p) => {
          if (active) {
            setBatch(estimate.record(p, performance.now()));
            setStatuses((current) => applyProgress(current, ids, p));
          }
        });
        setStatuses((current) => {
          const next = { ...current };
          for (const { book_id, result } of sent.outcomes) {
            if (book_id !== null)
              next[book_id] =
                "Ok" in result
                  ? { stage: "sent" }
                  : { stage: "failed", error: result.Err };
          }
          return next;
        });
        return sent;
      } catch (error) {
        setStatuses((current) => {
          const next = { ...current };
          for (const id of ids) {
            if (next[id]?.stage !== "sent" && next[id]?.stage !== "failed")
              next[id] = { stage: "failed", error: String(error) };
          }
          return next;
        });
        throw error;
      } finally {
        active = false;
        setBatch(null);
      }
    },
    [],
  );

  /** Their copies are gone, so how sending them went no longer matters. */
  const forget = useCallback(
    (ids: BookId[]) =>
      setStatuses((previous) => {
        const next = { ...previous };
        for (const id of ids) delete next[id];
        return next;
      }),
    [],
  );
  const clear = useCallback(() => setStatuses({}), []);

  return { statuses, batch, run, forget, clear };
}

export type Transfers = ReturnType<typeof useTransferProgress>;
