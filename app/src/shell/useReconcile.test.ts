import { expect, it } from "vitest";
import type { Reconciled } from "../api/bindings";
import { reconciledMessage } from "./useReconcile";

const nothing: Reconciled = {
  series: 0,
  grouped: 0,
  positions: 0,
  layout: 0,
  places: { to_reader: 0, to_kobo: 0 },
  reading: 0,
  annotations: 0,
};

it("says what connecting changed, and nothing when only reading it", () => {
  const read = { ...nothing, reading: 3, annotations: 2 };
  expect(reconciledMessage(read, "Kobo")).toBe(null);
  expect(
    reconciledMessage({ ...nothing, layout: 1, series: 2, grouped: 1 }, "Kobo"),
  ).toBe(
    "Parallax set your reading layout on 1 book, added series details to 2 books and filed 1 book into collections on your Kobo. Eject to see the changes.",
  );
});
