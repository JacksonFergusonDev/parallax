import { useEffect, useState } from "react";
import type { BookDetail, CoverInfo } from "./api/bindings";
import { coverInfo } from "./api/covers";
import {
  type Book,
  bookDetail,
  peekBookDetail,
  putBookDetail,
} from "./api/library";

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

function extractDetail(book: Book): BookDetail {
  return {
    contributors: book.contributors ?? null,
    language: book.language ?? null,
    publisher: book.publisher ?? null,
    published: book.published ?? null,
    description: book.description ?? null,
    identifiers: book.identifiers ?? [],
    metadata_origins: book.metadata_origins,
    words: book.words ?? null,
  };
}

function mergeDetail(book: Book, detail: BookDetail | null): Book {
  if (!detail || hasDetail(book)) return book;
  return {
    ...detail,
    ...book,
    contributors:
      book.contributors !== undefined ? book.contributors : detail.contributors,
    language: book.language !== undefined ? book.language : detail.language,
    publisher: book.publisher !== undefined ? book.publisher : detail.publisher,
    published: book.published !== undefined ? book.published : detail.published,
    description:
      book.description !== undefined ? book.description : detail.description,
    identifiers:
      book.identifiers !== undefined ? book.identifiers : detail.identifiers,
    metadata_origins:
      book.metadata_origins !== undefined
        ? book.metadata_origins
        : detail.metadata_origins,
    words: book.words !== undefined ? book.words : detail.words,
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
    const inlineDetail = hasDetail(book) ? extractDetail(book) : null;
    if (inlineDetail) putBookDetail(book.id, inlineDetail);
    const cachedDetail = inlineDetail ?? peekBookDetail(book.id) ?? null;
    const loadDetail = cachedDetail
      ? Promise.resolve(cachedDetail)
      : bookDetail(book.id).catch(() => null);
    const loadCover = coverInfo(book.id).catch(() => null);

    const timer = setTimeout(
      () =>
        alive &&
        setShown((s) =>
          s?.book.id === book.id
            ? {
                ...s,
                book,
                detail: cachedDetail ?? s.detail,
              }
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
  if (shown.book.id === book.id) {
    const detail = hasDetail(book)
      ? extractDetail(book)
      : (shown.detail ?? peekBookDetail(book.id) ?? null);
    return { book: mergeDetail(book, detail), cover: shown.cover };
  }
  return { book: mergeDetail(shown.book, shown.detail), cover: shown.cover };
}
