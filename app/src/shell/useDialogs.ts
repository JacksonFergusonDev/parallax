// Which of the library's windows are open, each with what it was opened for.
import type { BookId } from "../api/bindings";
import { useCallback, useState } from "react";
import type { ReviewGroup } from "../components/DuplicateReview";
import type { Purpose } from "../components/ImportReview";
import type { RevertScope } from "../components/RevertChanges";
import type { ReviewBatch } from "../importReview";

interface Dialogs {
  /** What searching inside books was opened with. */
  searchInside: string;
  /** Naming a new collection for selected books already on the Kobo. */
  newCollection: true;
  exporting: { ids: BookId[]; selection: boolean };
  duplicates: Promise<ReviewGroup<BookId>[]>;
  /** Books being looked up for series, genres and descriptions. */
  enhancing: BookId[];
  checking: true;
  tools: true;
  tuningUp: true;
  /** Choosing covers found wanting by Check library, or what's left to decide
   *  after tuning up. */
  fixing: { batch: ReviewBatch; purpose: Purpose };
  reverting: RevertScope;
  calibre: true;
  goodreads: true;
  tidyingGenres: true;
}

export type DialogName = keyof Dialogs;

/** One that's only open or closed needs no second argument. */
export type ShowDialog = <K extends DialogName>(
  name: K,
  ...what: true extends Dialogs[K] ? [] : [Dialogs[K]]
) => void;

export function useDialogs() {
  const [open, setOpen] = useState<Partial<Dialogs>>({});
  const show: ShowDialog = useCallback(
    (name, ...what) => setOpen((d) => ({ ...d, [name]: what[0] ?? true })),
    [],
  );
  const close = useCallback(
    (name: DialogName) => setOpen((d) => ({ ...d, [name]: undefined })),
    [],
  );
  return { open, show, close };
}

export type DialogState = ReturnType<typeof useDialogs>;
