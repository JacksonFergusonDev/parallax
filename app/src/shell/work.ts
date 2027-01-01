/** What the library is busy with, apart from adding books: dropped files and
 * the watched folder can add some while books are being sent. */
export type Work =
  "removing" | "sending" | "updating" | "ejecting" | "exporting" | "emailing";

export type SetWork = (work: Work | null) => void;

/** What keeps the library's buttons off. */
export type Busy = Work | "importing";
