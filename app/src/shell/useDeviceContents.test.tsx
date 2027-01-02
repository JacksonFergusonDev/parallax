// @vitest-environment jsdom
import { act } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { Collection, DeviceInfo, OnDevice } from "../api/bindings";
import { listCollections } from "../api/collections";
import { booksOnDevice, deviceBooks } from "../api/devices";
import { book, copyOf, kobo, later, renderHook } from "./testing";
import { useDeviceContents } from "./useDeviceContents";
import { bookIds } from "../dev/ids";

vi.mock("../api/collections");
vi.mock("../api/devices");
vi.mock("../api/settings", () => ({
  onSettingChange: vi.fn(async () => () => {}),
}));

beforeEach(() => {
  vi.mocked(booksOnDevice).mockReset().mockResolvedValue([]);
  vi.mocked(deviceBooks).mockReset().mockResolvedValue([]);
  vi.mocked(listCollections).mockReset().mockResolvedValue([]);
});

const books = [book(1), book(2)];
const contentsOf = (device: DeviceInfo | null) =>
  renderHook(({ device }) => useDeviceContents(device, books), { device });

it("drops what it asked a device that has since gone", async () => {
  const [first, second] = [kobo("one"), kobo("two")];
  const copies = later<OnDevice[]>();
  const shelves = later<Collection[]>();
  const { result, render } = await contentsOf(first);
  vi.mocked(booksOnDevice).mockReturnValueOnce(copies.promise);
  vi.mocked(listCollections).mockReturnValueOnce(shelves.promise);
  await act(async () => {
    void result.current.refreshCopies(first);
    void result.current.refreshCollections(first);
  });
  await render({ device: second });
  await act(async () => {
    copies.resolve([copyOf(1)]);
    shelves.resolve([{ name: "Old", book_count: 1 }]);
  });
  expect(result.current.onDevice.size).toBe(0);
  expect(result.current.collections).toEqual([]);
  expect(result.current.isConnected(first)).toBe(false);
  expect(result.current.isConnected(second)).toBe(true);
});

it("keeps the answer to the latest question", async () => {
  const device = kobo();
  const { result } = await contentsOf(device);
  const [older, newer] = [later<OnDevice[]>(), later<OnDevice[]>()];
  vi.mocked(booksOnDevice)
    .mockReturnValueOnce(older.promise)
    .mockReturnValueOnce(newer.promise);
  await act(async () => {
    void result.current.refreshCopies(device);
    void result.current.refreshCopies(device);
  });
  await act(async () => newer.resolve([copyOf(1), copyOf(2, true)]));
  await act(async () => older.resolve([]));
  expect(books.map(result.current.stateOf)).toEqual(["on", "stale"]);
});

it("forgets what changed once the device goes", async () => {
  const device = kobo();
  vi.mocked(booksOnDevice).mockResolvedValue([copyOf(1), copyOf(2)]);
  const { result, render } = await contentsOf(device);
  await act(async () => {
    result.current.markUpdated(device, bookIds(1));
    result.current.markRemoved(device, bookIds(2));
  });
  expect(books.map(result.current.stateOf)).toEqual(["updated", "removed"]);
  expect(result.current.ejectShowsChanges).toBe(true);
  await render({ device: null });
  // A batch that ends after the cable is pulled.
  await act(async () => result.current.markUpdated(device, bookIds(1)));
  expect(books.map(result.current.stateOf)).toEqual([undefined, undefined]);
  expect(result.current.ejectShowsChanges).toBe(false);
});

it("keeps the collections shown when they can't be read again", async () => {
  const device = kobo();
  const shelf = { name: "Shelf", book_count: 2 };
  vi.mocked(listCollections).mockResolvedValue([shelf]);
  const { result } = await contentsOf(device);
  vi.mocked(listCollections).mockRejectedValueOnce("Device unavailable");
  await act(async () => result.current.refreshCollections(device));
  expect(result.current.collections).toEqual([shelf]);
});
