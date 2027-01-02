import { describe, expect, it } from "vitest";
import type { Proposal, ProposedGenre } from "./api/bindings";
import { batches, fixedLines, splitSure } from "./tuneUp";
import { bookId, bookIds } from "./dev/ids";

const proposal = (over: Partial<Proposal>): Proposal => ({
  book_id: bookId(1),
  series: null,
  genres: [],
  problems: [],
  ...over,
});
const genre = (name: string, confident: boolean): ProposedGenre => ({
  name,
  confident,
  sources: ["Open Library"],
});

describe("batches", () => {
  it("covers every book once", () => {
    expect(batches(bookIds(1, 2, 3, 4, 5), 2)).toEqual([[1, 2], [3, 4], [5]]);
    expect(batches([], 2)).toEqual([]);
  });
});

describe("splitSure", () => {
  it("saves what's sure and leaves the rest of the same book", () => {
    const { accepted, unsure } = splitSure([
      proposal({
        authors: {
          names: ["Ann Author"],
          sources: ["File name", "Open Library"],
          confident: true,
        },
        series: {
          name: "Saga",
          index: "1",
          source: "Wikidata",
          confident: false,
        },
        genres: [genre("Fantasy", true), genre("History", false)],
      }),
    ]);
    expect(accepted).toHaveLength(1);
    expect(accepted[0]).toMatchObject({
      book_id: 1,
      authors: ["Ann Author"],
      author_sources: ["File name", "Open Library"],
      series: null,
      genres: ["Fantasy"],
    });
    expect(unsure).toHaveLength(1);
    expect(unsure[0].authors).toBeUndefined();
    expect(unsure[0].series?.name).toBe("Saga");
    // A guess adds nothing once a genre is sure.
    expect(unsure[0].genres).toEqual([]);
  });

  it("asks nothing about a book whose matches were all sure", () => {
    const { accepted, unsure } = splitSure([
      proposal({ genres: [genre("Fantasy", true)] }),
    ]);
    expect(accepted).toHaveLength(1);
    expect(unsure).toEqual([]);
  });

  it("saves nothing that's only a guess", () => {
    const { accepted, unsure } = splitSure([
      proposal({ genres: [genre("History", false)] }),
      proposal({ book_id: bookId(2) }),
    ]);
    expect(accepted).toEqual([]);
    expect(unsure.map((p) => p.book_id)).toEqual([1]);
  });
});

describe("fixedLines", () => {
  it("says only what was done", () => {
    expect(fixedLines({ repaired: 1, retagged: 0, detailed: 12 })).toEqual([
      "Repaired links or cover pages in 1 book",
      "Filled in details for 12 books",
    ]);
    expect(fixedLines({ repaired: 0, retagged: 0, detailed: 0 })).toEqual([]);
  });
});
