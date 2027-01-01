// Which of the library's books are listed, and how: searched, filtered,
// sorted and grouped. Each stage is memoised on its own, so that selecting a
// book or a device poll doesn't go through every book again.
import { useCallback, useMemo, useState } from "react";
import { coverSrc } from "../api/covers";
import type { Book } from "../api/library";
import { useViewState } from "../components/ViewControls";
import {
  colorColumn,
  generatedColor,
  useCoverColors,
  useSettledSort,
} from "../coverColor";
import {
  defaultOrder,
  filterBooks,
  libraryColumns,
  seriesGroups,
  type LibraryKey,
} from "../library";
import {
  filterLibrary,
  libraryFacets,
  NO_FILTER,
  withoutKobo,
  type BookFacts,
  type LibraryFilter,
} from "../libraryFilter";
import { applySort } from "../sort";

export const LIBRARY_KEYS = [
  ...libraryColumns(() => undefined).map((c) => c.key),
  "color" as const,
];

/** `facts` is what the connected device adds to each book. */
export function useLibraryView(
  books: Book[],
  facts: BookFacts,
  deviceName: string,
  connected: boolean,
) {
  const [query, setQuery] = useState("");
  const [bySeries, setBySeries] = useState(false);
  const [filter, setFilter] = useState<LibraryFilter>(NO_FILTER);
  const { mode, setMode, sort, setSort } = useViewState<LibraryKey>(
    "library",
    LIBRARY_KEYS,
    "grid",
  );

  const columns = useMemo(
    () => libraryColumns(facts.deviceState, deviceName),
    [facts.deviceState, deviceName],
  );
  const covers = useMemo(
    () =>
      books.flatMap((b) => {
        const key = coverSrc(b);
        return key && b.cover ? [{ key, path: b.cover }] : [];
      }),
    [books],
  );
  const { colorOf, loading: colorsLoading } = useCoverColors(
    sort?.key === "color",
    covers,
  );
  const sortColumns = useMemo(
    () => [
      ...columns,
      colorColumn<Book, LibraryKey>("color", (b) => {
        const key = coverSrc(b);
        return key ? colorOf(key) : generatedColor(b.title);
      }),
    ],
    [columns, colorOf],
  );
  const shownSort = useSettledSort(sort, colorsLoading);
  // Put in order once; searching and filtering keep it.
  const ordered = useMemo(() => defaultOrder(books), [books]);
  const searched = useMemo(() => filterBooks(ordered, query), [ordered, query]);
  // Memoised: a new object each render would refilter and re-sort every book.
  const shownFilter = useMemo(
    () => (connected ? filter : withoutKobo(filter)),
    [connected, filter],
  );
  const facets = useMemo(
    () => libraryFacets(searched, shownFilter, facts),
    [searched, shownFilter, facts],
  );
  const visible = useMemo(
    () =>
      applySort(
        filterLibrary(searched, shownFilter, facts),
        shownSort,
        sortColumns,
      ),
    [searched, shownFilter, facts, shownSort, sortColumns],
  );
  const groups = useMemo(
    () => (bySeries ? seriesGroups(visible) : []),
    [bySeries, visible],
  );
  /** The ids of what's listed, in the order it's in. */
  const order = useMemo(
    () =>
      (bySeries ? groups.flatMap((group) => group.members) : visible).map(
        (b) => b.id,
      ),
    [bySeries, groups, visible],
  );
  /** The books `filter` would leave of what was searched for. */
  const matching = useCallback(
    (filter: LibraryFilter) => filterLibrary(searched, filter, facts),
    [searched, facts],
  );

  return {
    query,
    setQuery,
    filter: shownFilter,
    setFilter,
    facets,
    matching,
    visible,
    groups,
    order,
    layout: {
      mode,
      setMode,
      sort,
      setSort,
      bySeries,
      setBySeries,
      columns,
      sortColumns,
      colorsLoading,
    },
  };
}

export type LibraryView = ReturnType<typeof useLibraryView>;
