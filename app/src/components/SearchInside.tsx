import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { coverSrc } from "../api/covers";
import type { Book } from "../api/library";
import { openReader } from "../api/windows";
import type {
  BookHit,
  BookId,
  IndexActivity,
  Passage,
  SearchInfo,
  SearchResults,
} from "../api/bindings";
import {
  onSearchIndex,
  pauseIndexing,
  searchActivity,
  searchBooks,
  searchInfo,
  setSearchInside,
} from "../api/search";
import { formatBytes } from "../formatBytes";
import { announce } from "../a11y/announce";
import { Dialog } from "./Dialog";
import { GeneratedCover } from "./GeneratedCover";
import "./searchInside.css";

/** Typing settles for this long before searching. */
const SETTLE_MS = 200;
const BOOKS = 20;
const MORE_PASSAGES = 10;
/** The most books one request can ask for. */
const MOST_BOOKS = 50;

interface Props {
  initial: string;
  books: Book[];
  onClose: () => void;
}

/** What has been asked for and answered, for one query. */
interface Answer {
  query: string;
  results: SearchResults;
}

/** "1 book", "1,200 books". */
const count = (n: number, noun: string) =>
  `${n.toLocaleString("en-US")} ${noun}${n === 1 ? "" : "s"}`;

/** The same search again, keeping what was opened further. */
function refreshed(old: SearchResults, next: SearchResults): SearchResults {
  const was = new Map(old.books.map((b) => [b.book_id, b]));
  const now = new Set(next.books.map((b) => b.book_id));
  const kept = next.books.map((b) => {
    const before = was.get(b.book_id);
    return before &&
      before.matches === b.matches &&
      before.passages.length > b.passages.length
      ? { ...b, passages: before.passages }
      : b;
  });
  const beyond = old.books
    .slice(next.books.length)
    .filter((b) => !now.has(b.book_id));
  return { ...next, books: [...kept, ...beyond].slice(0, next.total_books) };
}

/** Passages that match, across every book in the library. */
export function SearchInside({ initial, books, onClose }: Props) {
  const [query, setQuery] = useState(initial);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [openError, setOpenError] = useState<string | null>(null);
  const [activity, setActivity] = useState<IndexActivity | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [info, setInfo] = useState<SearchInfo | null>(null);
  const [turning, setTurning] = useState(false);
  /** Passes that changed what a search would find. */
  const changes = activity?.changes ?? 0;
  const [loadingMore, setLoadingMore] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  /** Only the latest search may answer. */
  const run = useRef(0);
  const byId = useMemo(() => new Map(books.map((b) => [b.id, b])), [books]);

  // Only on opening: later it would wipe what's typed at the next key.
  useEffect(() => {
    input.current?.select();
  }, []);

  useEffect(() => {
    let alive = true;
    searchInfo().then(
      (next) => alive && setInfo(next),
      (e) => alive && setError(String(e)),
    );
    return () => {
      alive = false;
    };
  }, [attempt]);

  const enabled = info?.enabled ?? false;
  /** As it was last shown, for a search that runs again. */
  const shown = useRef<Answer | null>(null);
  useEffect(() => {
    shown.current = answer;
  }, [answer]);

  useEffect(() => {
    if (!enabled) return;
    const mine = ++run.current;
    const again = shown.current?.query === query ? shown.current : null;
    const timer = setTimeout(
      () => {
        const limit = Math.min(
          Math.max(BOOKS, again?.results.books.length ?? 0),
          MOST_BOOKS,
        );
        searchBooks(query, { limit }).then(
          (results) => {
            if (mine !== run.current) return;
            const old =
              shown.current?.query === query ? shown.current.results : null;
            setAnswer({
              query,
              results: old ? refreshed(old, results) : results,
            });
            setError(null);
          },
          (e) => mine === run.current && setError(String(e)),
        );
      },
      shown.current && !again ? SETTLE_MS : 0,
    );
    return () => clearTimeout(timer);
  }, [query, attempt, changes, enabled]);

  useEffect(() => {
    let alive = true;
    const follow = (next: IndexActivity) => {
      if (alive) setActivity(next);
    };
    const stop = onSearchIndex(follow);
    searchActivity().then(follow, () => {});
    return () => {
      alive = false;
      void stop.then((f) => f());
    };
  }, []);

  const turnOn = () => {
    setTurning(true);
    setSearchInside(true)
      .then(setInfo, (e) => setOpenError(String(e)))
      .finally(() => setTurning(false));
  };

  const open = (book: BookId, passage: Passage) => {
    setOpenError(null);
    const { href, quote, fraction } = passage;
    openReader(book, { href, quote, fraction }).catch((e) =>
      setOpenError(String(e)),
    );
  };

  /** Appends to the current answer, unless the query has changed since. */
  const loadMore = useCallback(
    async (
      options: Parameters<typeof searchBooks>[1],
      join: (old: SearchResults, next: SearchResults) => SearchResults,
    ) => {
      if (!answer) return;
      const mine = run.current;
      setLoadingMore(true);
      try {
        const next = await searchBooks(answer.query, options);
        if (mine === run.current)
          setAnswer({
            query: answer.query,
            results: join(answer.results, next),
          });
      } catch (e) {
        setError(String(e));
      } finally {
        setLoadingMore(false);
      }
    },
    [answer],
  );
  const morePassages = (book: BookHit) =>
    loadMore(
      {
        book: book.book_id,
        offset: book.passages.length,
        passages: MORE_PASSAGES,
      },
      (old, next) => ({
        ...old,
        books: old.books.map((b) =>
          b.book_id === book.book_id
            ? {
                ...b,
                passages: [...b.passages, ...(next.books[0]?.passages ?? [])],
              }
            : b,
        ),
      }),
    );
  const moreBooks = () =>
    loadMore(
      { offset: answer?.results.books.length, limit: BOOKS },
      (old, next) => ({
        ...old,
        books: [
          ...old.books,
          ...next.books.filter(
            (n) => !old.books.some((b) => b.book_id === n.book_id),
          ),
        ],
      }),
    );

  /** Arrows move between the field and the passages. */
  const move = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const passages = [
      ...(list.current?.querySelectorAll<HTMLElement>(".inside-passage") ?? []),
    ];
    if (!passages.length) return;
    e.preventDefault();
    const at = passages.indexOf(document.activeElement as HTMLElement);
    const next = at + (e.key === "ArrowDown" ? 1 : -1);
    if (next < 0) input.current?.focus();
    else passages[Math.min(next, passages.length - 1)].focus();
  };

  const results = answer?.results;
  const searched = answer?.query.trim() ?? "";
  const pending = results
    ? Math.max(
        0,
        results.status.books -
          results.status.indexed -
          results.status.failed -
          results.status.unavailable,
      )
    : 0;
  const togglePause = () => {
    const paused = !activity?.paused;
    setActivity((a) => a && { ...a, paused });
    void pauseIndexing(paused).catch((e) => setOpenError(String(e)));
  };

  const summary = !results
    ? null
    : results.relaxed
      ? "No passage has every word. These have some of them."
      : `${count(results.total_matches, "passage")} in ${count(results.total_books, "book")}`;
  const nothing = `No passages match “${searched}”${pending > 0 ? " in the books read so far" : ""}.`;
  const found =
    !error && enabled && searched && results
      ? results.books.length
        ? summary
        : nothing
      : null;
  const reading = !enabled
    ? null
    : activity?.low_space
      ? "Indexing is waiting for disk space."
      : activity?.paused && pending > 0
        ? "Indexing is paused."
        : activity?.indexing
          ? "Reading your books. Results may be incomplete."
          : null;
  const stopped = activity?.error
    ? `Indexing stopped: ${activity.error}`
    : "Finished reading your books.";
  // Said once for each search, not again as books are read behind it, and once
  // when reading starts, waits or ends, not for each book.
  const said = useRef<{ query: string | null; reading: string | null }>({
    query: null,
    reading: null,
  });
  useEffect(() => {
    const was = said.current;
    const words = [
      found && searched !== was.query ? found : "",
      reading !== was.reading && enabled ? (reading ?? stopped) : "",
    ];
    said.current = { query: found ? searched : null, reading };
    if (words.some(Boolean)) announce(words.filter(Boolean).join(" "));
  }, [found, searched, reading, stopped, enabled]);

  return (
    <Dialog
      label="Search inside books"
      className="search-inside"
      onClose={onClose}
      onKeyDown={move}
    >
      <div className="modal-head">
        <h2>Search inside books</h2>
        <button className="secondary" onClick={onClose}>
          Close
        </button>
      </div>
      <input
        ref={input}
        type="search"
        aria-label="Words to find inside books"
        placeholder="A line you remember, or an “exact phrase” in quotes"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        autoFocus
      />
      <div className="inside-status">
        {enabled &&
          (activity?.low_space ? (
            <span className="inside-warning">
              Indexing is waiting for disk space: {""}
              {formatBytes(activity.low_space.free)} free, and it needs{" "}
              {formatBytes(activity.low_space.needed)}.
            </span>
          ) : (
            (pending > 0 || activity?.indexing) && (
              <>
                <span>
                  {activity?.paused
                    ? `Indexing is paused with ${count(pending, "book")} left.`
                    : activity?.busy
                      ? "Another copy of Parallax is reading your books."
                      : activity?.indexing
                        ? `Reading your books: ${activity.done} of ${activity.total}. Results may be incomplete.`
                        : `${count(pending, "book")} ${pending === 1 ? "is" : "are"} still to be read.`}
                </span>
                <button
                  className="link"
                  aria-label={
                    activity?.paused ? "Resume indexing" : "Pause indexing"
                  }
                  onClick={togglePause}
                >
                  {activity?.paused ? "Resume" : "Pause"}
                </button>
              </>
            )
          ))}
        {activity?.error && (
          <span className="inside-warning">
            Indexing stopped: {activity.error}
          </span>
        )}
        {enabled && !!results?.status.failed && (
          <span>{count(results.status.failed, "book")} couldn’t be read.</span>
        )}
        {enabled && !!results?.status.unavailable && (
          <span>
            {count(results.status.unavailable, "book")}’
            {results.status.unavailable === 1
              ? "s file isn’t"
              : " files aren’t"}{" "}
            available.
          </span>
        )}
      </div>
      {openError && (
        <p className="notice notice-error" role="alert">
          {openError}
        </p>
      )}
      <div className="inside-results" ref={list}>
        {error ? (
          <div className="modal-empty" role="alert">
            <p>Search didn’t work.</p>
            <p className="muted">{error}</p>
            <button
              className="secondary"
              onClick={() => {
                setError(null);
                setAttempt((n) => n + 1);
              }}
            >
              Try again
            </button>
          </div>
        ) : info && !info.enabled ? (
          <div className="modal-empty">
            <p>
              Parallax can read your {count(info.books, "book")} in the
              background and keep an index of their words, so you can find a
              line you remember in any of them.
            </p>
            <p className="muted">
              The index would take about {formatBytes(info.estimate_bytes)} on
              this computer. You can turn this off, and delete the index, in
              Settings › Library.
            </p>
            <button className="primary" disabled={turning} onClick={turnOn}>
              Turn on
            </button>
          </div>
        ) : !results ? (
          <p className="modal-empty muted">Searching…</p>
        ) : !searched ? (
          <p className="modal-empty muted">
            Type words you remember to find them in any book. Comics aren’t
            searched.
          </p>
        ) : results.books.length === 0 ? (
          <p className="modal-empty muted">{nothing}</p>
        ) : (
          <>
            <p className="muted inside-summary">{summary}</p>
            {results.books.map((hit) => (
              <Found
                key={hit.book_id}
                hit={hit}
                book={byId.get(hit.book_id)}
                onOpen={(passage) => open(hit.book_id, passage)}
                onMore={() => void morePassages(hit)}
                busy={loadingMore}
              />
            ))}
            {results.books.length < results.total_books && (
              <button
                className="secondary"
                disabled={loadingMore}
                onClick={() => void moreBooks()}
              >
                More books
              </button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

/** One book's matching passages. Their text comes from the book, so it is only
 * ever shown as text. */
function Found({
  hit,
  book,
  busy,
  onOpen,
  onMore,
}: {
  hit: BookHit;
  book: Book | undefined;
  busy: boolean;
  onOpen: (passage: Passage) => void;
  onMore: () => void;
}) {
  const src = book ? coverSrc(book) : null;
  const author = hit.authors.join(", ");
  const left = hit.matches - hit.passages.length;
  return (
    <section className="inside-book" aria-label={hit.title}>
      <div className="inside-cover">
        {src ? (
          <img src={src} alt="" />
        ) : (
          <GeneratedCover title={hit.title} author={author} size="mini" />
        )}
      </div>
      <div className="inside-detail">
        <h3>{hit.title}</h3>
        {author && <p className="muted">{author}</p>}
        <ul>
          {hit.passages.map((passage, i) => (
            <li key={i}>
              <button
                className="inside-passage"
                onClick={() => onOpen(passage)}
              >
                <span className="inside-chapter">
                  {passage.chapter ?? "Untitled section"} ·{" "}
                  {Math.round(passage.fraction * 100)}%
                </span>
                <span>
                  {passage.snippet.map((part, j) =>
                    part.hit ? (
                      <mark key={j}>{part.text}</mark>
                    ) : (
                      <span key={j}>{part.text}</span>
                    ),
                  )}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {left > 0 && (
          <button
            className="link"
            aria-description={hit.title}
            disabled={busy}
            onClick={onMore}
          >
            Show more from this book ({left} left)
          </button>
        )}
      </div>
    </section>
  );
}
