// Each line marked below has to stay a type error, which `pnpm typecheck`
// checks: if the ids stop being told apart, it reports the mark as unused.
import { expect, expectTypeOf, test } from "vitest";
import {
  bookId,
  bookIds,
  contentId,
  deviceAddress,
  devicePath,
  highlightId,
} from "../dev/ids";
import type {
  BookId,
  ContentId,
  DeviceAddress,
  DevicePath,
  HighlightId,
} from "./bindings";

const take = {
  book: (id: BookId) => id,
  books: (ids: BookId[]) => ids,
  highlight: (id: HighlightId) => id,
  content: (id: ContentId) => id,
  path: (path: DevicePath) => path,
  device: (address: DeviceAddress) => address,
};

test("an id is a plain number or text when sent", () => {
  expect(JSON.stringify(take.books(bookIds(1, 2)))).toBe("[1,2]");
  expect(JSON.stringify(take.path(devicePath("a.epub")))).toBe('"a.epub"');
  expectTypeOf(take.book(bookId(1))).toExtend<number>();
  expectTypeOf(
    take.device(deviceAddress("/Volumes/KOBOeReader")),
  ).toExtend<string>();
});

test("one kind of id can't pass for another", () => {
  // @ts-expect-error A highlight isn't a book.
  take.book(highlightId(1));
  // @ts-expect-error A book isn't a highlight.
  take.highlight(bookId(1));
  // @ts-expect-error Nor is any number a book.
  take.book(1);
  // @ts-expect-error Nor are several.
  take.books([1, 2]);
  // @ts-expect-error A path isn't a content id.
  take.content(devicePath("a.epub"));
  // @ts-expect-error A content id isn't a path.
  take.path(contentId("file:///mnt/onboard/a.epub"));
  // @ts-expect-error Where a device is isn't a file on it.
  take.path(deviceAddress("/Volumes/KOBOeReader"));
  // @ts-expect-error Nor is any text a device.
  take.device("/Volumes/KOBOeReader");
});
