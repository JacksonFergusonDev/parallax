import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Highlight, HighlightSource } from "../api/bindings";
import { peekHighlights, refreshHighlights } from "../api/highlights";
import type { Book } from "../api/library";
import { openReader } from "../api/windows";
import {
  copyText,
  filterRows,
  highlightRows,
  NO_FILTERS,
  readerPlace,
  SOURCE_NAMES,
  sortRows,
  sourcesLabel,
  type Filters,
  type Row,
  type Sort,
} from "../highlights";
import { COLOR_NAMES, COLOR_VALUES, COLORS } from "../reader/highlights";
import type { HighlightColor } from "../api/bindings";
import { useAnnounce } from "../a11y/announce";
import { HighlightsExport } from "./HighlightsExport";
import { ShelfArt } from "./ShelfArt";
import "./highlightsView.css";

/** How many are drawn at first, and added as you scroll. */
export const PAGE = 100;

const SORT_KEY = "parallax.highlightSort";

function savedSort(): Sort {
  try {
    return localStorage.getItem(SORT_KEY) === "book" ? "book" : "newest";
  } catch {
    return "newest";
  }
}

const dates = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

function day(date: string) {
  const parsed = new Date(date);
  return Number.isNaN(parsed.getTime()) ? null : dates.format(parsed);
}

const isColor = (c: string | null): c is HighlightColor =>
  COLORS.includes(c as HighlightColor);

interface CardProps {
  row: Row;
  /** Name the book, unless it's in the heading above. */
  named: boolean;
  /** Null clears what was said about the last action. */
  onError: (message: string | null) => void;
}

const Card = memo(function Card({ row, named, onError }: CardProps) {
  const { highlight: h, book, date } = row;
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  const removed = h.on_device === false;
  const about = [
    named && book.title,
    named && book.authors.join(", "),
    h.chapter,
    sourcesLabel(h.sources),
    date && day(date),
    isColor(h.color) && COLOR_NAMES[h.color],
    removed && "Removed from the device, kept here",
  ].filter(Boolean);
  const label = h.place
    ? h.place.href.startsWith("comic-page/")
      ? "Open page"
      : "Open passage"
    : "Open book";
  // There are many of each button, so its name says which highlight it's for.
  const text = h.text || h.note || book.title;
  const which = text.length > 60 ? `${text.slice(0, 60)}…` : text;
  useAnnounce(copied ? "Copied" : null);

  return (
    <li className={removed ? "highlight removed" : "highlight"}>
      {h.text && (
        <blockquote
          style={
            isColor(h.color)
              ? { borderLeftColor: COLOR_VALUES[h.color] }
              : undefined
          }
        >
          {h.text}
        </blockquote>
      )}
      {h.note && <p className="highlight-note">{h.note}</p>}
      <div className="highlight-foot">
        <p className="muted">{about.join(" · ")}</p>
        <button
          type="button"
          className="link"
          aria-label={`${copied ? "Copied" : "Copy"}: ${which}`}
          onClick={() => {
            onError(null);
            navigator.clipboard.writeText(copyText(row)).then(
              () => setCopied(true),
              (e) => onError(`Couldn't copy: ${String(e)}`),
            );
          }}
        >
          {copied ? "Copied" : "Copy"}
        </button>
        <button
          type="button"
          className="link"
          aria-label={`${label}: ${which}`}
          title={
            h.place
              ? undefined
              : "Parallax can't find this passage in its copy, so the book opens where you left off"
          }
          onClick={() => {
            onError(null);
            openReader(book.id, readerPlace(h)).catch((e) =>
              onError(String(e)),
            );
          }}
        >
          {label}
        </button>
      </div>
    </li>
  );
});

/** Rows in the order given, split wherever the book changes. */
function byBook(rows: Row[]) {
  const groups: { book: Book; rows: Row[] }[] = [];
  for (const row of rows) {
    const last = groups[groups.length - 1];
    if (last?.book.id === row.book.id) last.rows.push(row);
    else groups.push({ book: row.book, rows: [row] });
  }
  return groups;
}

/** Calls `more` as the end of the list comes near. */
function More({ more }: { more: () => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (typeof IntersectionObserver === "undefined" || !ref.current) return;
    const observer = new IntersectionObserver(
      (entries) => entries.some((e) => e.isIntersecting) && more(),
      { rootMargin: "600px" },
    );
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, [more]);
  return (
    <button ref={ref} type="button" className="secondary more" onClick={more}>
      Show more
    </button>
  );
}

interface Props {
  /** Highlights is the source on screen. */
  active: boolean;
  library: Book[];
}

/** Every highlight and note, from your devices and Parallax. */
export function HighlightsView({ active, library }: Props) {
  const [items, setItems] = useState<Highlight[] | null>(
    () => peekHighlights() ?? null,
  );
  const [error, setError] = useState<string | null>(null);
  const [filters, setFilters] = useState<Filters>(NO_FILTERS);
  const [sort, setSortState] = useState<Sort>(savedSort);
  const [limit, setLimit] = useState(PAGE);
  const [exporting, setExporting] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // Read again each time it's looked at, keeping what's drawn meanwhile:
  // highlights are made in reader windows, which can't tell this one.
  useEffect(() => {
    if (!active) return;
    let alive = true;
    const load = () =>
      refreshHighlights().then(
        (next) => {
          if (!alive) return;
          setItems(next);
          setError(null);
        },
        (e) => alive && setError(String(e)),
      );
    void load();
    window.addEventListener("focus", load);
    return () => {
      alive = false;
      window.removeEventListener("focus", load);
    };
  }, [active, library, attempt]);

  const change = (next: Partial<Filters>) => {
    setFilters((prev) => ({ ...prev, ...next }));
    setLimit(PAGE);
    setActionError(null);
  };
  const setSort = (next: Sort) => {
    setSortState(next);
    setLimit(PAGE);
    setActionError(null);
    try {
      localStorage.setItem(SORT_KEY, next);
    } catch {
      // The choice then lasts until the window closes.
    }
  };

  const rows = useMemo(
    () => highlightRows(items ?? [], library),
    [items, library],
  );
  const sorted = useMemo(() => sortRows(rows, sort), [rows, sort]);
  // Typing stays quick with thousands of highlights.
  const deferred = useDeferredValue(filters);
  const found = useMemo(() => filterRows(sorted, deferred), [sorted, deferred]);

  const options = useMemo(() => {
    const books = new Map(rows.map((r) => [r.book.id, r.book]));
    const sources = new Set(rows.flatMap((r) => r.highlight.sources));
    const colors = new Set(rows.map((r) => r.highlight.color));
    return {
      books: [...books.values()].sort((a, b) => a.title.localeCompare(b.title)),
      sources: (Object.keys(SOURCE_NAMES) as HighlightSource[]).filter((s) =>
        sources.has(s),
      ),
      colors: COLORS.filter((c) => colors.has(c)),
    };
  }, [rows]);

  const more = useCallback(() => setLimit((n) => n + PAGE), []);

  if (!items && !error)
    return <p className="muted empty">Reading your highlights…</p>;
  if (!items)
    return (
      <div className="reading-empty">
        <p className="notice notice-error wrap" role="alert">
          Couldn't read your highlights: {error}
        </p>
        <button
          type="button"
          className="secondary"
          onClick={() => {
            setError(null);
            setAttempt((n) => n + 1);
          }}
        >
          Try again
        </button>
      </div>
    );
  if (rows.length === 0)
    return (
      <div className="reading-empty">
        {error && <p className="notice notice-error wrap">{error}</p>}
        <ShelfArt />
        <p className="dropzone-title">No highlights yet</p>
        <p className="muted">
          Highlight a passage while you read in Parallax. Highlights and notes
          from books you sent to a Kobo or Kindle appear here after you connect
          it.
        </p>
      </div>
    );

  const filtered = found.length < rows.length;
  const visible = found.slice(0, limit);
  const card = (row: Row) => (
    <Card
      key={row.highlight.key}
      row={row}
      named={sort === "newest"}
      onError={setActionError}
    />
  );
  const shownBooks = new Set(found.map((r) => r.book.id)).size;

  return (
    <div className="reading-page highlights">
      <div className="highlight-filters">
        <input
          type="search"
          aria-label="Search highlights"
          placeholder="Search text, notes, title or author"
          value={filters.search}
          onChange={(e) => change({ search: e.target.value })}
        />
        <select
          aria-label="Book"
          value={filters.book ?? ""}
          onChange={(e) =>
            change({ book: e.target.value ? Number(e.target.value) : null })
          }
        >
          <option value="">All books</option>
          {options.books.map((b) => (
            <option key={b.id} value={b.id}>
              {b.title}
            </option>
          ))}
        </select>
        {options.sources.length > 1 && (
          <select
            aria-label="Made on"
            value={filters.source ?? ""}
            onChange={(e) =>
              change({
                source: (e.target.value || null) as HighlightSource | null,
              })
            }
          >
            <option value="">Made anywhere</option>
            {options.sources.map((s) => (
              <option key={s} value={s}>
                {SOURCE_NAMES[s]}
              </option>
            ))}
          </select>
        )}
        {options.colors.length > 1 && (
          <select
            aria-label="Colour"
            value={filters.color ?? ""}
            onChange={(e) => change({ color: e.target.value || null })}
          >
            <option value="">Any colour</option>
            {options.colors.map((c) => (
              <option key={c} value={c}>
                {COLOR_NAMES[c]}
              </option>
            ))}
          </select>
        )}
        <label className="highlight-has-note">
          <input
            type="checkbox"
            checked={filters.notes}
            onChange={(e) => change({ notes: e.target.checked })}
          />
          Has a note
        </label>
      </div>
      <div className="highlight-summary">
        <p className="muted" role="status">
          {found.length} {found.length === 1 ? "highlight" : "highlights"} in{" "}
          {shownBooks} {shownBooks === 1 ? "book" : "books"}
          {error && ` · couldn't refresh: ${error}`}
        </p>
        <div className="segmented" role="group" aria-label="Sort">
          {(
            [
              ["newest", "Newest"],
              ["book", "By book"],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              aria-pressed={sort === value}
              className={sort === value ? "active" : ""}
              onClick={() => setSort(value)}
            >
              {label}
            </button>
          ))}
        </div>
        <button
          type="button"
          className="secondary"
          disabled={found.length === 0}
          onClick={() => setExporting(true)}
        >
          Export…
        </button>
      </div>
      {actionError && (
        <p className="notice notice-error wrap" role="alert">
          {actionError}
        </p>
      )}
      {found.length === 0 ? (
        <div className="reading-empty">
          <p className="dropzone-title">No highlights match</p>
          <button
            type="button"
            className="secondary"
            onClick={() => change(NO_FILTERS)}
          >
            Clear search and filters
          </button>
        </div>
      ) : sort === "newest" ? (
        <ul className="highlight-list">{visible.map(card)}</ul>
      ) : (
        byBook(visible).map((group) => (
          <section key={group.book.id}>
            <h2>{group.book.title}</h2>
            {group.book.authors.length > 0 && (
              <p className="muted highlight-author">
                {group.book.authors.join(", ")}
              </p>
            )}
            <ul className="highlight-list">{group.rows.map(card)}</ul>
          </section>
        ))
      )}
      {found.length > limit && <More more={more} />}
      {exporting && (
        <HighlightsExport
          shown={filtered ? found.map((r) => r.highlight.key) : null}
          shownBooks={shownBooks}
          total={rows.length}
          onClose={() => setExporting(false)}
        />
      )}
    </div>
  );
}
