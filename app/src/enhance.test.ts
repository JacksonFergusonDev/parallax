import { describe, expect, it } from "vitest";
import type { Proposal } from "./api/bindings";
import {
  countChanges,
  initialSelection,
  selectAll,
  toAccepted,
  toggleGenre,
  toggleDetails,
  toggleSeries,
  withChanges,
} from "./enhance";
import { bookId } from "./dev/ids";

const proposals: Proposal[] = [
  {
    book_id: bookId(1),
    series: {
      name: "Discworld",
      index: "1",
      source: "Wikidata",
      confident: true,
    },
    genres: [
      { name: "Fantasy", sources: ["Open Library"], confident: true },
      { name: "Humor", sources: ["Apple Books"], confident: false },
    ],
    problems: [],
  },
  {
    book_id: bookId(2),
    series: {
      name: "Dover Thrift Editions",
      index: null,
      source: "Wikidata",
      confident: false,
    },
    genres: [],
    problems: ["Google Books: rate limited"],
  },
  { book_id: bookId(3), series: null, genres: [], problems: [] },
];

describe("enhance selection", () => {
  it("ticks only confident proposals", () => {
    const sel = initialSelection(proposals);
    expect(countChanges(sel)).toBe(2);
    expect(toAccepted(proposals, sel)).toEqual([
      {
        book_id: 1,
        series: ["Discworld", "1"],
        genres: ["Fantasy"],
        series_source: "Wikidata",
        genre_sources: { Fantasy: ["Open Library"] },
      },
    ]);
  });

  it("toggles single changes", () => {
    let sel = initialSelection(proposals);
    sel = toggleGenre(sel, bookId(1), "Humor");
    sel = toggleSeries(sel, bookId(1));
    sel = toggleSeries(sel, bookId(2));
    expect(toAccepted(proposals, sel)).toEqual([
      {
        book_id: 1,
        series: null,
        genres: ["Fantasy", "Humor"],
        genre_sources: { Fantasy: ["Open Library"], Humor: ["Apple Books"] },
      },
      {
        book_id: 2,
        series: ["Dover Thrift Editions", null],
        genres: [],
        series_source: "Wikidata",
      },
    ]);
  });

  it("selects all or none", () => {
    expect(countChanges(selectAll(proposals, true))).toBe(4);
    expect(toAccepted(proposals, selectAll(proposals, false))).toEqual([]);
  });

  it("hides books with nothing to change", () => {
    expect(withChanges(proposals).map((p) => p.book_id)).toEqual([1, 2]);
  });

  it("accepts a series-level synopsis only after review and carries its source", () => {
    const record = {
      catalog: "mangainfo" as const,
      url: "https://mangainfo.com/series/berserk",
      issue_id: null,
    };
    const details = {
      authors: [],
      contributors: [],
      description: "Sample synopsis",
      publisher: null,
      confident: false,
    };
    const proposal: Proposal = {
      book_id: bookId(4),
      series: null,
      genres: [],
      problems: [],
      record,
      details,
    };
    const selection = initialSelection([proposal]);
    expect(toAccepted([proposal], selection)).toEqual([]);
    expect(toAccepted([proposal], toggleDetails(selection, bookId(4)))).toEqual(
      [
        {
          book_id: 4,
          series: null,
          genres: [],
          record,
          details,
          details_source: "Mangainfo",
        },
      ],
    );
  });

  it.each([
    ["metron", "Metron"],
    ["mangainfo", "Mangainfo"],
  ] as const)(
    "keeps a %s record only with something it credits",
    (catalog, name) => {
      const record = { catalog, url: "u", issue_id: null };
      const proposal: Proposal = {
        book_id: bookId(5),
        authors: { names: ["A"], sources: [name], confident: false },
        series: { name: "S", index: "1", source: name, confident: false },
        genres: [
          { name: "Fantasy", sources: [name], confident: false },
          { name: "Humor", sources: ["Open Library"], confident: false },
        ],
        problems: [],
        record,
      };
      const accept = (choice: Partial<Record<"authors" | "series", true>>) =>
        toAccepted(
          [proposal],
          new Map([
            [bookId(5), { series: false, genres: new Set(), ...choice }],
          ]),
        )[0]?.record;
      expect(accept({ authors: true })).toEqual(record);
      expect(accept({ series: true })).toEqual(record);
      const genre = (picked: string) =>
        toAccepted(
          [proposal],
          new Map([[bookId(5), { series: false, genres: new Set([picked]) }]]),
        )[0].record;
      expect(genre("Fantasy")).toEqual(record);
      expect(genre("Humor")).toBeUndefined();
    },
  );
});
