// What "Tune up library" saves by itself and what it leaves for you. Pure, so
// it's testable.
import type { Accepted, BookId, Proposal } from "./api/bindings";
import { initialSelection, toAccepted, withChanges } from "./enhance";
import { plural } from "./importReview";

/** Books looked up before what's found is saved: closing the window part way
 * through a large library keeps everything up to the last batch. */
export const BATCH = 20;

export const batches = (ids: BookId[], size = BATCH): BookId[][] =>
  Array.from({ length: Math.ceil(ids.length / size) }, (_, i) =>
    ids.slice(i * size, (i + 1) * size),
  );

/** Sure matches to save now, and the rest, which need a decision. */
export function splitSure(proposals: Proposal[]): {
  accepted: Accepted[];
  unsure: Proposal[];
} {
  return {
    accepted: toAccepted(proposals, initialSelection(proposals)),
    unsure: withChanges(
      proposals.map((p) => ({
        ...p,
        authors: p.authors?.confident ? undefined : p.authors,
        series: p.series?.confident ? null : p.series,
        // Guesses add nothing once the book has a genre that's sure.
        genres: p.genres.some((g) => g.confident) ? [] : p.genres,
        details: p.details?.confident ? undefined : p.details,
      })),
    ),
  };
}

export interface Fixed {
  repaired: number;
  retagged: number;
  /** Books given an author, series, genre or description. */
  detailed: number;
}

/** What was done without asking, a line each. */
export const fixedLines = ({ repaired, retagged, detailed }: Fixed) =>
  [
    repaired && `Repaired links or cover pages in ${plural(repaired, "book")}`,
    retagged && `Tidied the genres of ${plural(retagged, "book")}`,
    detailed && `Filled in details for ${plural(detailed, "book")}`,
  ].filter((line): line is string => !!line);
