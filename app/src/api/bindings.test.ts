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
import { onSettingChange, setSetting, type SettingKeySaving } from "./settings";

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

test("a checkbox takes only a setting with its one value", () => {
  expectTypeOf<"kobo_rules">().toExtend<SettingKeySaving<"off">>();
  expectTypeOf<"kobo_layout">().toExtend<SettingKeySaving<"on">>();
  // @ts-expect-error Search inside is "on" or "off", and off with no value.
  const search: SettingKeySaving<"off"> = "search_inside";
  // @ts-expect-error Hyphenation has three states, not two.
  const hyphenation: SettingKeySaving<"on"> = "kepub_hyphenation";
  expect([search, hyphenation]).toHaveLength(2);
});

// Never run: these are for `pnpm typecheck` to check.
export const settingsTakeOnlyTheirOwnValues = () => {
  void setSetting("theme", "dusk");
  void setSetting("theme", null);
  void setSetting("saved_searches", "[]");
  // @ts-expect-error Not a theme.
  void setSetting("theme", "neon");
  // @ts-expect-error No value means the system's.
  void setSetting("theme", "system");
  // @ts-expect-error This switch is on unless "off".
  void setSetting("kobo_rules", "on");
  // @ts-expect-error Not a setting.
  void setSetting("them", null);
  onSettingChange(({ key, value }) => {
    // @ts-expect-error Reader windows are "one" or nothing.
    if (key === "reader_windows") return value === "each";
  });
};
