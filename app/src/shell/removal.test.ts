import { ask, message } from "@tauri-apps/plugin-dialog";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { OnDevice } from "../api/bindings";
import { booksOnDevice } from "../api/devices";
import { removeBooks } from "../api/library";
import type { DeviceChanges } from "./deviceChanges";
import { libraryRemoval, PATIENCE } from "./removal";
import { copyOf, kobo, later } from "./testing";
import type { DeviceContents } from "./useDeviceContents";
import type { Work } from "./work";

vi.mock("@tauri-apps/plugin-dialog");
vi.mock("../api/devices");
vi.mock("../api/library");

const remove = vi.fn<DeviceChanges["remove"]>();
const prepare = (working: Work | null) =>
  libraryRemoval({
    writable: kobo(),
    working,
    contents: {
      isConnected: () => true,
    } as Partial<DeviceContents> as DeviceContents,
    changes: { remove } as Partial<DeviceChanges> as DeviceChanges,
    onRemoved: () => {},
    refresh: async () => {},
  });
const question = () => vi.mocked(ask).mock.calls[0][0];

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(ask).mockResolvedValue(true);
});
afterEach(() => {
  vi.useRealTimers();
});

it("asks right away during a send, without claiming what's on the Kobo", async () => {
  const removal = await prepare("sending")([1, 2]);
  expect(booksOnDevice).not.toHaveBeenCalled();
  expect(question()).toBe(
    "Remove 2 books from your library? Parallax is still using your Kobo, so it can't check for copies there, and any it has will stay. To remove those too, cancel and try again once your Kobo isn't busy.",
  );
  await removal!.run(() => {});
  expect(vi.mocked(removeBooks).mock.calls[0][0]).toEqual([1, 2]);
  expect(remove).not.toHaveBeenCalled();
});

it("stops waiting for a Kobo that's busy with something else", async () => {
  const copies = later<OnDevice[]>();
  vi.mocked(booksOnDevice).mockReturnValue(copies.promise);
  const removal = prepare(null)([1]);
  await vi.advanceTimersByTimeAsync(PATIENCE - 1);
  expect(ask).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(question()).toContain("still using your Kobo");
  await removal;
  // An answer after the question was put doesn't change what was agreed to.
  copies.resolve([copyOf(1)]);
  await (await removal)!.run(() => {});
  expect(remove).not.toHaveBeenCalled();
});

it("offers the copies on a Kobo that answers", async () => {
  vi.mocked(booksOnDevice).mockResolvedValue([copyOf(1)]);
  await prepare("exporting")([1]);
  expect(vi.mocked(message).mock.calls[0][0]).toContain(
    "One selected book has a copy on your Kobo.",
  );
  vi.mocked(booksOnDevice).mockResolvedValue([]);
  await prepare(null)([1]);
  expect(question()).toBe("Remove 1 book from your library?");
});
