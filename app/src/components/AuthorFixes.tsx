import { useMemo, useState } from "react";
import type {
  Accepted,
  BookId,
  DeviceAddress,
  ImportProgress,
  ProposedAuthors,
} from "../api/bindings";
import { type Book, updateBook } from "../api/library";
import {
  enhanceApply,
  enhancePropose,
  onEnhanceProgress,
} from "../api/metadata";
import { authorGroups, sameNames } from "../checks";
import { fromForm, toForm } from "../library";
import { plural } from "../importReview";
import { useWindowing } from "../useWindowing";

const groupKey = (g: ReturnType<typeof authorGroups>[number]) => g.key;

interface Props {
  books: Book[];
  /** A connected Kobo whose folders are used as clues. */
  mount: DeviceAddress | null;
  /** Opens a book's details. */
  onShow: (id: BookId) => void;
  /** Saved: these books have authors now. */
  onSaved: (ids: BookId[]) => void;
}

/**
 * Looks up who wrote books that don't say, and saves what you confirm. Books
 * in one series share an answer, so a long series needs one name typed once.
 */
export function AuthorFixes({ books, mount, onShow, onSaved }: Props) {
  const groups = useMemo(() => authorGroups(books), [books]);
  const sections = useMemo(() => [groups], [groups]);
  const { windowed, parts, start, onFocus } = useWindowing(sections, groupKey, {
    size: groups.length,
    scrollerSelector: ".author-fixes",
    itemSelector: "[data-window-item]",
  });
  const sectionPart = parts.find((p) => p.kind === "section");
  const [found, setFound] = useState<Map<BookId, ProposedAuthors> | null>(null);
  const [typed, setTyped] = useState<Map<string, string>>(new Map());
  const [progress, setProgress] = useState<ImportProgress | null>(null);
  const [busy, setBusy] = useState<"looking" | "saving" | null>(null);
  const [error, setError] = useState<string | null>(null);

  /** What was found for a group, the surest first. */
  const suggestion = (ids: BookId[]) =>
    ids
      .flatMap((id) => found?.get(id) ?? [])
      .sort((a, b) => Number(b.confident) - Number(a.confident))[0];
  const value = (key: string, ids: BookId[]) =>
    typed.get(key) ??
    (suggestion(ids)?.confident ? suggestion(ids)!.names.join(", ") : "");

  const look = async () => {
    setBusy("looking");
    setError(null);
    const unlisten = onEnhanceProgress(setProgress);
    try {
      const proposals = await enhancePropose(
        books.map((b) => b.id),
        mount,
      );
      setFound(
        new Map(
          proposals.flatMap((p) =>
            p.authors ? [[p.book_id, p.authors] as const] : [],
          ),
        ),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      unlisten.then((stop) => stop());
      setProgress(null);
      setBusy(null);
    }
  };

  const ready = groups.filter((g) =>
    value(
      g.key,
      g.books.map((b) => b.id),
    ).trim(),
  );
  const count = ready.reduce((n, g) => n + g.books.length, 0);

  const save = async () => {
    setBusy("saving");
    setError(null);
    const saved: BookId[] = [];
    const accepted: Accepted[] = [];
    const manual: { book: Book; names: string }[] = [];
    for (const group of ready) {
      const ids = group.books.map((b) => b.id);
      const names = value(group.key, ids);
      const from = suggestion(ids);
      const useProposal = from && sameNames(names, from.names);
      for (const book of group.books) {
        if (useProposal && book.metadata_origins?.authors?.kind !== "manual") {
          accepted.push({
            book_id: book.id,
            authors: from.names,
            author_sources: from.sources,
            series: null,
            genres: [],
          });
        } else {
          manual.push({ book, names });
        }
      }
    }
    try {
      if (accepted.length) {
        await enhanceApply(accepted);
        saved.push(...accepted.map((a) => a.book_id));
      }
      for (const { book, names } of manual) {
        await updateBook(
          book.id,
          fromForm({ ...toForm(book), authors: names }),
        );
        saved.push(book.id);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
      if (saved.length) onSaved(saved);
    }
  };

  return (
    <>
      {error && (
        <p className="notice notice-error wrap" role="alert">
          {error}
        </p>
      )}
      <ul
        className="author-fixes"
        ref={start}
        onFocus={(e) => onFocus(e, 0)}
        data-window-section={0}
        data-window-rows=""
        aria-label={
          windowed
            ? `${groups.length.toLocaleString()} books or series`
            : undefined
        }
      >
        {(sectionPart?.rows ?? []).flatMap((part) => {
          if (part.kind === "space") {
            return [
              <li
                key={part.key}
                aria-hidden="true"
                data-window-space=""
                className="window-space"
                style={{ height: part.height }}
              />,
            ];
          }
          return groups.slice(part.from, part.to).map((group, idx) => {
            const ids = group.books.map((b) => b.id);
            const from = suggestion(ids);
            const current = value(group.key, ids);
            return (
              <li
                key={group.key}
                data-window-item=""
                aria-setsize={windowed ? groups.length : undefined}
                aria-posinset={windowed ? part.from + idx + 1 : undefined}
              >
                <div className="author-fix-book">
                  {group.books.length === 1 ? (
                    <button className="link" onClick={() => onShow(ids[0])}>
                      {group.name}
                    </button>
                  ) : (
                    <strong>{group.name}</strong>
                  )}
                  {group.books.length > 1 && (
                    <span className="muted">
                      {group.books.map((b) => b.title).join(", ")}
                    </span>
                  )}
                </div>
                <div className="author-fix-name">
                  <input
                    aria-label={`Author of ${group.name}`}
                    placeholder="Author's name"
                    value={current}
                    disabled={busy !== null}
                    onChange={(e) =>
                      setTyped((t) => new Map(t).set(group.key, e.target.value))
                    }
                  />
                  {from && sameNames(current, from.names) ? (
                    <span className="muted">
                      Source: {from.sources.join(", ")}
                    </span>
                  ) : from && !from.confident ? (
                    <button
                      className="link"
                      disabled={busy !== null}
                      onClick={() =>
                        setTyped((t) =>
                          new Map(t).set(group.key, from.names.join(", ")),
                        )
                      }
                    >
                      Maybe {from.names.join(", ")}? Use this
                    </button>
                  ) : (
                    found &&
                    !from &&
                    !current && (
                      <span className="muted">
                        Nothing found. Type the name if you know it.
                      </span>
                    )
                  )}
                </div>
              </li>
            );
          });
        })}
      </ul>
      <div className="check-fix">
        <button
          className={count ? "secondary" : "primary"}
          disabled={busy !== null}
          onClick={look}
        >
          {busy === "looking"
            ? progress
              ? `Looking up ${progress.index} of ${progress.total}…`
              : "Looking…"
            : found
              ? "Look again"
              : `Find ${books.length === 1 ? "the author" : "authors"}`}
        </button>
        {count > 0 && (
          <button className="primary" disabled={busy !== null} onClick={save}>
            {busy === "saving"
              ? "Saving…"
              : `Save ${count === 1 ? "author" : `authors of ${plural(count, "book")}`}`}
          </button>
        )}
      </div>
    </>
  );
}
