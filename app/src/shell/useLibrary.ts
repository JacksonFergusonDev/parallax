// The books in the library, with what Goodreads says about each.
import { useCallback, useEffect, useMemo, useState } from "react";
import type { GoodreadsMatch } from "../api/bindings";
import { goodreadsMatches } from "../api/goodreads";
import { onHighlightsChanged } from "../api/highlights";
import { type Book, listBooks } from "../api/library";
import type { Notify } from "./notice";

export function useLibrary(notify: Notify) {
  const [stored, setBooks] = useState<Book[]>([]);
  /** Which books are on your Goodreads shelves, by library id. */
  const [goodreads, setGoodreads] = useState<Record<string, GoodreadsMatch>>(
    {},
  );
  const books = useMemo(
    () =>
      stored.map((b) =>
        goodreads[b.id] ? { ...b, goodreads: goodreads[b.id] } : b,
      ),
    [stored, goodreads],
  );
  const [loaded, setLoaded] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setBooks(await listBooks());
      setGoodreads(await goodreadsMatches().catch(() => ({})));
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    } finally {
      setLoaded(true);
    }
  }, [notify]);

  const refreshGoodreads = useCallback(
    () => goodreadsMatches().then(setGoodreads, () => undefined),
    [],
  );

  /** Shows books that were just saved, without reading the rest again. */
  const replace = useCallback((updated: Book[]) => {
    const byId = new Map(updated.map((b) => [b.id, b]));
    setBooks((bs) => bs.map((b) => byId.get(b.id) ?? b));
  }, []);

  useEffect(() => {
    void refreshGoodreads();
    listBooks()
      .then(setBooks)
      .catch((e) => notify({ kind: "error", text: String(e) }))
      .finally(() => setLoaded(true));
  }, [notify, refreshGoodreads]);

  // A highlight made in a reader window changes the counts shown here.
  useEffect(() => {
    const unlisten = onHighlightsChanged(() => void refresh());
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [refresh]);

  return { books, goodreads, loaded, refresh, refreshGoodreads, replace };
}

export type Library = ReturnType<typeof useLibrary>;
