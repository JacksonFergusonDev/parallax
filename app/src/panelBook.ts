import { useEffect, useState } from "react";
import {
  bookDetail,
  coverInfo,
  peekBookDetail,
  type Book,
  type BookDetail,
  type CoverInfo,
} from "./api";

/** How long a busy library may hold up the panel before it opens without the
 * cover's size or full details, which then follow when they arrive. */
const MAX_WAIT_MS = 150;

export interface PanelBook {
  book: Book;
  cover: CoverInfo | null;
}

/** Whether `book` already carries the detail-only fields omitted from `library_list`. */
function hasDetail(book: Book): boolean {
  return (
    book.description !== undefined &&
    book.identifiers !== undefined &&
    book.contributors !== undefined
  );
}

function mergeDetail(book: Book, detail: BookDetail | null): Book {
  if (!detail) return book;
  return {
    ...detail,
    ...book,
    contributors: book.contributors ?? detail.contributors,
    language: book.language ?? detail.language,
    publisher: book.publisher ?? detail.publisher,
    published: book.published ?? detail.published,
    description: book.description ?? detail.description,
    identifiers: book.identifiers ?? detail.identifiers,
    metadata_origins: book.metadata_origins ?? detail.metadata_origins,
    words: book.words ?? detail.words,
  };
}

/**
 * The book for the edit panel, along with its cover's size and on-demand
 * details. Keeps showing the previous book until the next one's details and
 * cover size are known, a few milliseconds later, so the panel changes in one
 * paint instead of its buttons shifting after it.
 */
export function usePanelBook(book: Book | null): PanelBook | null {
  const [shown, setShown] = useState<{
    book: Book;
    detail: BookDetail | null;
    cover: CoverInfo | null;
  } | null>(null);

  // Forgotten on deselecting, or reopening would flash the previous book.
  if (!book && shown) setShown(null);

  useEffect(() => {
    if (!book) return;
    let alive = true;
    const cachedDetail = hasDetail(book)
      ? null
      : (peekBookDetail(book.id) ?? null);
    const loadDetail = hasDetail(book)
      ? Promise.resolve(null)
      : cachedDetail
        ? Promise.resolve(cachedDetail)
        : bookDetail(book.id).catch(() => null);
    const loadCover = coverInfo(book.id).catch(() => null);

    const timer = setTimeout(
      () =>
        alive &&
        setShown((s) =>
          s?.book.id === book.id
            ? s
            : { book, detail: cachedDetail, cover: null },
        ),
      MAX_WAIT_MS,
    );
    Promise.all([loadDetail, loadCover])
      .then(([detail, cover]) => {
        if (alive) setShown({ book, detail, cover });
      })
      .finally(() => clearTimeout(timer));
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [book]);

  if (!book || !shown) return null;
  // Edits to the open book show at once; only its detail fields and cover size
  // are supplied by the panel fetch. While switching to another book, keep the
  // previous one on screen until the next one's details and cover arrive.
  return shown.book.id === book.id
    ? { book: mergeDetail(book, shown.detail), cover: shown.cover }
    : { book: mergeDetail(shown.book, shown.detail), cover: shown.cover };
}
