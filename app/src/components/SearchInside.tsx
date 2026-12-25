import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { coverSrc, openReader, type Book } from "../api";
import {
  onSearchIndex,
  pauseIndexing,
  searchActivity,
  searchBooks,
  type BookHit,
  type IndexActivity,
  type Passage,
  type SearchResults,
} from "../bookSearch";
import { GeneratedCover } from "./GeneratedCover";
import "./searchInside.css";

/** Typing settles for this long before searching. */
const SETTLE_MS = 200;
const BOOKS = 20;
const MORE_PASSAGES = 10;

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

/** Passages that match, across every book in the library. */
export function SearchInside({ initial, books, onClose }: Props) {
  const [query, setQuery] = useState(initial);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [openError, setOpenError] = useState<string | null>(null);
  const [activity, setActivity] = useState<IndexActivity | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [loadingMore, setLoadingMore] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  /** Only the latest search may answer. */
  const run = useRef(0);
  const byId = useMemo(() => new Map(books.map((b) => [b.id, b])), [books]);

  useEffect(() => {
    input.current?.select();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      // A search field would otherwise only clear itself.
      e.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    const mine = ++run.current;
    const timer = setTimeout(
      () => {
        searchBooks(query, { limit: BOOKS }).then(
          (results) => {
            if (mine !== run.current) return;
            setAnswer({ query, results });
            setError(null);
          },
          (e) => mine === run.current && setError(String(e)),
        );
      },
      answer ? SETTLE_MS : 0,
    );
    return () => clearTimeout(timer);
    // `answer` only picks the delay; it mustn't start another search.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, attempt]);

  useEffect(() => {
    let alive = true;
    let indexing = false;
    const follow = (next: IndexActivity) => {
      if (!alive) return;
      // A finished pass may have added matches.
      if (indexing && !next.indexing) setAttempt((n) => n + 1);
      indexing = next.indexing;
      setActivity(next);
    };
    const stop = onSearchIndex(follow);
    searchActivity().then(follow, () => {});
    return () => {
      alive = false;
      void stop.then((f) => f());
    };
  }, []);

  const open = (book: number, passage: Passage) => {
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
        results.status.books - results.status.indexed - results.status.failed,
      )
    : 0;
  const togglePause = () => {
    const paused = !activity?.paused;
    setActivity((a) => a && { ...a, paused });
    void pauseIndexing(paused).catch((e) => setOpenError(String(e)));
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal search-inside"
        role="dialog"
        aria-modal="true"
        aria-labelledby="inside-title"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={move}
      >
        <div className="modal-head">
          <h2 id="inside-title">Search inside books</h2>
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
        <div className="inside-status" role="status">
          {(pending > 0 || activity?.indexing) && (
            <>
              <span>
                {activity?.paused
                  ? `Indexing is paused with ${pending} ${pending === 1 ? "book" : "books"} left.`
                  : activity?.indexing
                    ? `Reading your books: ${activity.done} of ${activity.total}. Results may be incomplete.`
                    : `${pending} ${pending === 1 ? "book is" : "books are"} still to be read.`}
              </span>
              <button className="link" onClick={togglePause}>
                {activity?.paused ? "Resume" : "Pause"}
              </button>
            </>
          )}
          {activity?.error && (
            <span className="inside-warning">
              Indexing stopped: {activity.error}
            </span>
          )}
          {!!results?.status.failed && (
            <span>
              {results.status.failed}{" "}
              {results.status.failed === 1 ? "book" : "books"} couldn’t be read.
            </span>
          )}
        </div>
        {openError && <p className="notice notice-error">{openError}</p>}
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
          ) : !results ? (
            <p className="modal-empty muted">Searching…</p>
          ) : !searched ? (
            <p className="modal-empty muted">
              Type words you remember to find them in any book. Comics aren’t
              searched.
            </p>
          ) : results.books.length === 0 ? (
            <p className="modal-empty muted">
              No passages match “{searched}”
              {pending > 0 ? " in the books read so far" : ""}.
            </p>
          ) : (
            <>
              <p className="muted inside-summary">
                {results.relaxed
                  ? "No passage has every word. These have some of them."
                  : `${results.total_matches} ${results.total_matches === 1 ? "passage" : "passages"} in ${results.total_books} ${results.total_books === 1 ? "book" : "books"}`}
              </p>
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
      </div>
    </div>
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
          <button className="link" disabled={busy} onClick={onMore}>
            Show more from this book ({left} left)
          </button>
        )}
      </div>
    </section>
  );
}
