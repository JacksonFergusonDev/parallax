// The library's books as covers, series shelves or rows, or why there are none.
import type { BookId } from "../api/bindings";
import type { Book } from "../api/library";
import { BookCard } from "../components/BookCard";
import { BookGrid, BookRows, BookShelves } from "../components/BookWindow";
import { LibraryRow } from "../components/LibraryRow";
import { ShelfArt } from "../components/ShelfArt";
import { listTracks, SortHeader } from "../components/ViewControls";
import type { DeviceState, SendStatus } from "../library";
import { isFiltered } from "../libraryFilter";
import { only, type Modifiers } from "../selection";
import type { LibraryView } from "./useLibraryView";

const bookId = (b: Book) => b.id;

interface AddingBooks {
  onFiles: () => void;
  onComicFolder: () => void;
  onCalibre: () => void;
  busy: boolean;
}

interface Props {
  listing: LibraryView;
  loaded: boolean;
  /** How many books are in the library. */
  total: number;
  /** "Kobo" or "Kindle", for what `stateOf` says. */
  deviceName: string;
  stateOf: (book: Book) => DeviceState;
  /** How sending each book is going, while there's a device. */
  statuses: Record<BookId, SendStatus> | null;
  selected: ReadonlySet<BookId>;
  onSelect: (id: BookId, e: Modifiers) => void;
  onShiftSelect: (from: Book, to: Book) => void;
  onNavigate: () => void;
  onDeselect: () => void;
  onClearFilters: () => void;
  onSearchInside: () => void;
  /** Ways to add books, for an empty library. */
  adding: AddingBooks;
}

export function LibraryBooks({
  listing,
  loaded,
  total,
  deviceName,
  stateOf,
  statuses,
  selected,
  onSelect,
  onShiftSelect,
  onNavigate,
  onDeselect,
  onClearFilters,
  onSearchInside,
  adding,
}: Props) {
  const { query, filter, visible, groups, layout } = listing;
  const { mode, sort, setSort, bySeries, columns } = layout;
  const statusOf = (id: BookId) => {
    const status = statuses?.[id];
    return status?.stage === "sent" ? undefined : status;
  };
  const renderCard = (b: Book) => (
    <BookCard
      key={b.id}
      book={b}
      selected={selected.has(b.id)}
      deviceState={stateOf(b)}
      deviceName={deviceName}
      status={statusOf(b.id)}
      onSelect={onSelect}
    />
  );
  return (
    <div
      className="scroll"
      onClick={(e) => e.target === e.currentTarget && onDeselect()}
    >
      {loaded && total === 0 ? (
        <EmptyShelves {...adding} />
      ) : visible.length === 0 && loaded ? (
        <NoMatches
          query={query}
          filtered={isFiltered(filter)}
          onClearFilters={onClearFilters}
          onSearchInside={onSearchInside}
        />
      ) : bySeries && mode === "grid" ? (
        <BookShelves
          groups={groups}
          keyOf={bookId}
          size={total}
          keep={only(selected)}
          onShiftSelect={onShiftSelect}
          onNavigate={onNavigate}
          render={renderCard}
        />
      ) : mode === "grid" ? (
        <BookGrid
          items={visible}
          keyOf={bookId}
          size={total}
          keep={only(selected)}
          onShiftSelect={onShiftSelect}
          onNavigate={onNavigate}
          render={renderCard}
        />
      ) : (
        <div
          className="book-list library-list"
          role="group"
          aria-label="Books"
          style={
            {
              "--tracks": listTracks(columns),
            } as React.CSSProperties
          }
        >
          <SortHeader columns={columns} sort={sort} onSort={setSort} />
          <BookRows
            groups={bySeries ? groups : [{ name: null, members: visible }]}
            keyOf={bookId}
            size={total}
            keep={only(selected)}
            onShiftSelect={onShiftSelect}
            onNavigate={onNavigate}
            heading={
              bySeries
                ? ({ name, members }) => (
                    <div role="heading" aria-level={2} className="series-row">
                      <span>
                        {name ?? "Without a series"} · {members.length}
                      </span>
                    </div>
                  )
                : undefined
            }
            render={(b) => (
              <LibraryRow
                key={b.id}
                book={b}
                selected={selected.has(b.id)}
                deviceState={stateOf(b)}
                deviceName={deviceName}
                status={statusOf(b.id)}
                onSelect={onSelect}
              />
            )}
          />
        </div>
      )}
    </div>
  );
}

function EmptyShelves({
  onFiles,
  onComicFolder,
  onCalibre,
  busy,
}: AddingBooks) {
  return (
    <div className="dropzone">
      <ShelfArt />
      <p className="dropzone-title">Your shelves are empty</p>
      <p className="muted">
        Drop EPUBs, DRM-free Kindle books, comics, or archives of books here.
      </p>
      <div className="dropzone-actions">
        <button className="secondary" onClick={onComicFolder} disabled={busy}>
          Add comic folder…
        </button>
        <button className="secondary" onClick={onFiles}>
          Choose files…
        </button>
        <button className="secondary" onClick={onCalibre}>
          Import from calibre…
        </button>
      </div>
    </div>
  );
}

function NoMatches({
  query,
  filtered,
  onClearFilters,
  onSearchInside,
}: {
  query: string;
  filtered: boolean;
  onClearFilters: () => void;
  onSearchInside: () => void;
}) {
  return (
    <div className="empty">
      {filtered ? (
        <>
          <p className="dropzone-title">Nothing on this shelf</p>
          <p className="muted">
            No books match these filters
            {query.trim() && ` and “${query}”`}.
          </p>
          <button className="secondary" onClick={onClearFilters}>
            Clear filters
          </button>
        </>
      ) : (
        <>
          <p className="dropzone-title">Nothing on the shelf by that name</p>
          <p className="muted">No books match “{query}”.</p>
          <button className="secondary" onClick={onSearchInside}>
            Search inside books
          </button>
        </>
      )}
    </div>
  );
}
