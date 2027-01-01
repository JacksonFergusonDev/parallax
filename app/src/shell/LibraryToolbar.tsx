import type { RefObject } from "react";
import { SlidersHorizontal, WandSparkles } from "lucide-react";
import { LibraryFilters } from "../components/LibraryFilters";
import { SavedSearches } from "../components/SavedSearches";
import { ViewControls } from "../components/ViewControls";
import type { LibraryFilter } from "../libraryFilter";
import type { LibraryView } from "./useLibraryView";

interface Props {
  listing: LibraryView;
  /** How many books are in the library, and how many are selected. */
  total: number;
  selected: number;
  /** A device is connected, and it's a "Kobo" or "Kindle". */
  connected: boolean;
  deviceName: string;
  onFilter: (filter: LibraryFilter) => void;
  onSearchInside: () => void;
  toolsButton: RefObject<HTMLButtonElement | null>;
  toolsOpen: boolean;
  onTools: () => void;
  onTuneUp: () => void;
  busy: boolean;
}

/** Library tools, and how its books are filtered, sorted and shown. */
export function LibraryToolbar({
  listing,
  total,
  selected,
  connected,
  deviceName,
  onFilter,
  onSearchInside,
  toolsButton,
  toolsOpen,
  onTools,
  onTuneUp,
  busy,
}: Props) {
  const { query, setQuery, filter, facets, visible, layout } = listing;
  const { mode, setMode, sort, setSort, sortColumns, colorsLoading } = layout;
  const { bySeries, setBySeries } = layout;
  return (
    <section className="library-toolbar" aria-label="Library controls">
      <div className="view-toolbar">
        <span className="muted">
          {visible.length === total
            ? `${total} ${total === 1 ? "book" : "books"}`
            : `${visible.length} of ${total}`}
        </span>
        {query.trim() && (
          <button className="link" onClick={onSearchInside}>
            Search inside books
          </button>
        )}
        <button
          className="secondary"
          ref={toolsButton}
          aria-haspopup="dialog"
          aria-expanded={toolsOpen}
          onClick={onTools}
        >
          <SlidersHorizontal />
          Library tools
        </button>
        <button
          className="secondary"
          disabled={busy}
          title="Fix everything that can be fixed across your library"
          onClick={onTuneUp}
        >
          <WandSparkles />
          Tune up library
        </button>
        <span className="spacer" />
        {selected > 0 && <span className="muted">{selected} selected</span>}
        <button
          className="group-series"
          aria-pressed={bySeries}
          onClick={() => setBySeries((value) => !value)}
        >
          Group by series
        </button>
        <ViewControls
          mode={mode}
          onMode={setMode}
          sort={sort}
          onSort={setSort}
          columns={sortColumns}
          note={colorsLoading ? "Reading cover colours…" : null}
        />
      </div>
      <LibraryFilters
        filter={filter}
        facets={facets}
        connected={connected}
        deviceName={deviceName}
        onChange={onFilter}
        leading={
          <SavedSearches
            query={query}
            filter={filter}
            onApply={(saved) => {
              setQuery(saved.query);
              onFilter(saved.filter);
            }}
          />
        }
      />
    </section>
  );
}
