// Selection state for reviewing series and genre proposals.
import type { Accepted, BookId, DeviceAddress, Proposal } from "./api/bindings";
import { enhancePropose } from "./api/metadata";
import { CATALOGS } from "./catalogs";

/** What's ticked for one book. */
export interface Choice {
  authors?: boolean;
  series: boolean;
  genres: Set<string>;
  details?: boolean;
}

export type Selection = Map<BookId, Choice>;

/** Proposals worth showing: something to change. */
export const withChanges = (proposals: Proposal[]) =>
  proposals.filter(
    (p) =>
      p.authors ||
      p.series !== null ||
      p.genres.length > 0 ||
      p.details ||
      p.issues?.length,
  );

export async function resolveIssue(
  bookId: BookId,
  issue: number,
  mount: DeviceAddress | null,
) {
  const [result] = await enhancePropose([bookId], mount, issue);
  if (!result || result.problems.length) {
    throw new Error(result?.problems.join(". ") || "Metron returned no issue.");
  }
  return result;
}

export function chooseResolved(selection: Selection, proposal: Proposal) {
  return new Map([...selection, ...initialSelection([proposal])]);
}

/** Confident proposals start ticked; unsure ones don't. */
export function initialSelection(proposals: Proposal[]): Selection {
  return new Map(
    proposals.map((p) => [
      p.book_id,
      {
        authors: p.authors?.confident ?? false,
        series: p.series?.confident ?? false,
        genres: new Set(p.genres.filter((g) => g.confident).map((g) => g.name)),
        details: p.details?.confident ?? false,
      },
    ]),
  );
}

export function toggleSeries(sel: Selection, id: BookId): Selection {
  const next = new Map(sel);
  const c = next.get(id) ?? { series: false, genres: new Set<string>() };
  next.set(id, { ...c, series: !c.series });
  return next;
}

export function toggleGenre(
  sel: Selection,
  id: BookId,
  genre: string,
): Selection {
  const next = new Map(sel);
  const c = next.get(id) ?? { series: false, genres: new Set<string>() };
  const genres = new Set(c.genres);
  if (genres.has(genre)) genres.delete(genre);
  else genres.add(genre);
  next.set(id, { ...c, genres });
  return next;
}

export function toggleAuthors(sel: Selection, id: BookId): Selection {
  const choice: Choice = sel.get(id) ?? { series: false, genres: new Set() };
  return new Map(sel).set(id, { ...choice, authors: !choice.authors });
}

export function toggleDetails(sel: Selection, id: BookId): Selection {
  const next = new Map(sel);
  const choice: Choice = next.get(id) ?? {
    series: false,
    genres: new Set<string>(),
  };
  next.set(id, { ...choice, details: !choice.details });
  return next;
}

/** Ticks or unticks everything. */
export function selectAll(proposals: Proposal[], on: boolean): Selection {
  return new Map(
    proposals.map((p) => [
      p.book_id,
      {
        authors: on && p.authors !== undefined,
        series: on && p.series !== null,
        genres: new Set(on ? p.genres.map((g) => g.name) : []),
        details: on && p.details !== undefined,
      },
    ]),
  );
}

export function countChanges(sel: Selection): number {
  let n = 0;
  for (const c of sel.values())
    n +=
      Number(c.authors ?? false) +
      Number(c.series) +
      c.genres.size +
      Number(c.details ?? false);
  return n;
}

export function toAccepted(proposals: Proposal[], sel: Selection): Accepted[] {
  return proposals.flatMap((p) => {
    const c = sel.get(p.book_id);
    if (!c) return [];
    const series =
      c.series && p.series
        ? ([p.series.name, p.series.index] as [string, string | null])
        : null;
    const selectedGenres = p.genres.filter((g) => c.genres.has(g.name));
    const genres = selectedGenres.map((g) => g.name);
    const details = c.details ? p.details : undefined;
    const authors = c.authors ? p.authors : undefined;
    if (!authors && !series && !genres.length && !details) return [];
    const catalog = p.record && CATALOGS[p.record.catalog].name;
    // The catalogue's record goes with anything taken from it.
    const record =
      catalog &&
      (details ||
        authors?.sources.includes(catalog) ||
        (series && p.series?.source === catalog) ||
        p.genres.some(
          (g) => c.genres.has(g.name) && g.sources.includes(catalog),
        ))
        ? p.record
        : undefined;
    const detailsSource =
      details && (details.source ?? (record ? catalog : undefined));
    return [
      {
        book_id: p.book_id,
        ...(authors && {
          authors: authors.names,
          author_sources: authors.sources,
        }),
        series,
        genres,
        ...(details && { details }),
        ...(record && { record }),
        ...(series && { series_source: p.series?.source }),
        ...(genres.length && {
          genre_sources: Object.fromEntries(
            selectedGenres.map((g) => [g.name, g.sources]),
          ),
        }),
        ...(detailsSource && { details_source: detailsSource }),
      },
    ];
  });
}
