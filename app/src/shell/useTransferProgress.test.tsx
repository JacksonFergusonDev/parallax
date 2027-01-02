// @vitest-environment jsdom
import { act } from "react";
import { expect, it } from "vitest";
import type { Progress, Sent } from "../api/bindings";
import { later, renderHook } from "./testing";
import { useTransferProgress } from "./useTransferProgress";
import { bookId, bookIds } from "../dev/ids";

const preparing = (index: number): Progress => ({
  stage: "preparing",
  index,
  total: 2,
  file: `Book ${index}`,
});

it("keeps how each book went, and nothing said after the batch ends", async () => {
  const { result } = await renderHook(() => useTransferProgress(), null);
  const batch = later<Sent>();
  let report!: (p: Progress) => void;
  let sent!: Promise<Sent>;
  await act(async () => {
    sent = result.current.run(bookIds(7, 8), (to) => {
      report = to;
      return batch.promise;
    });
  });
  expect(result.current.statuses[bookId(8)]).toEqual({ stage: "queued" });
  await act(async () => report(preparing(1)));
  expect(result.current.statuses[bookId(7)].stage).toBe("preparing");
  expect(result.current.batch?.total).toBe(2);
  const outcome = { source: "a.epub", device_path: null };
  await act(async () => {
    batch.resolve({
      outcomes: [
        { ...outcome, book_id: 7, result: { Ok: { skipped_pages: [] } } },
        { ...outcome, book_id: 8, result: { Err: "No space" } },
      ],
      filing_error: null,
    } as unknown as Sent);
    await sent;
    report(preparing(2));
  });
  expect(result.current.batch).toBe(null);
  expect(result.current.statuses).toEqual({
    7: { stage: "sent" },
    8: { stage: "failed", error: "No space" },
  });
  await act(async () => result.current.forget(bookIds(8)));
  expect(result.current.statuses).toEqual({ 7: { stage: "sent" } });
});

it("marks the books a failed batch never got to", async () => {
  const { result } = await renderHook(() => useTransferProgress(), null);
  await act(async () => {
    await expect(
      result.current.run(bookIds(7), () => Promise.reject("Unplugged")),
    ).rejects.toBe("Unplugged");
  });
  expect(result.current.batch).toBe(null);
  expect(result.current.statuses[bookId(7)]).toEqual({
    stage: "failed",
    error: "Unplugged",
  });
});
