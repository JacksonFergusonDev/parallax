// Your library: listing, editing and removing books, and its snapshots.
import type {
  BookDetail,
  BookId,
  BookSummary,
  GoodreadsMatch,
  LibraryBook,
  MetadataEdit,
} from "./bindings";
import { coverSearchTag, peek, put, read, readCurrent, write } from "./cached";
import { call, progressArgs, type ReportBookProgress } from "./ipc";

/** A book as the main window shows it. The list carries what every book needs
 * to be drawn; the rest is loaded when book details open. */
export interface Book
  extends BookSummary, Partial<Omit<BookDetail, "metadata_origins">> {
  /** Absolute path of the cover thumbnail. */
  cover: LibraryBook["cover"];
  /** Progress last seen on a device. */
  reading?: LibraryBook["reading"];
  /** Highlights and notes, from devices and Parallax. */
  annotations?: LibraryBook["annotations"];
  /** From your saved Goodreads shelves; added by the window, not the library. */
  goodreads?: GoodreadsMatch;
}

export const listBooks = () => readCurrent("library_list", {}, ["library"]);
export const bookDetail = (id: BookId) =>
  readCurrent("library_book_detail", { id }, ["library"]);
export const peekBookDetail = (id: BookId) =>
  peek("library_book_detail", { id });
export const putBookDetail = (id: BookId, detail: BookDetail) =>
  put("library_book_detail", { id }, detail, ["library"]);
export const setComicKind = (
  id: BookId,
  kind: Book["kind"],
  direction: Book["direction"],
) =>
  write("library_set_comic_kind", { id, kind, direction }, [
    "library",
    "plans",
  ]);
export const comicSpreads = (id: BookId) =>
  read("library_comic_spreads", { id }, ["library"]);
export const updateBook = (id: BookId, edit: MetadataEdit) =>
  write("library_update", { id, edit }, [
    "library",
    "plans",
    coverSearchTag(id),
  ]);
export const removeBooks = (ids: BookId[], report?: ReportBookProgress) =>
  write("library_remove", { ids, ...progressArgs(report) }, [
    "library",
    "plans",
    ...ids.map(coverSearchTag),
  ]);
export const librarySnapshots = () => call("library_snapshots");
export const libraryRestore = (file: string) =>
  write("library_restore", { file }, ["library", "plans"]);
