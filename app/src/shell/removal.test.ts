import { ask, message } from "@tauri-apps/plugin-dialog";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { OnDevice } from "../api/bindings";
import { booksOnDevice, knownBooksOnDevice } from "../api/devices";
import { removeBooks } from "../api/library";
import type { SendStatus } from "../library";
import type { DeviceChanges } from "./deviceChanges";
import { libraryRemoval, PATIENCE } from "./removal";
import { copyOf, kobo, later } from "./testing";
import type { DeviceContents } from "./useDeviceContents";
import type { Transfers } from "./useTransferProgress";
import type { Work } from "./work";
import { bookIds } from "../dev/ids";

vi.mock("@tauri-apps/plugin-dialog");
vi.mock("../api/devices");
vi.mock("../api/library");

const remove = vi.fn<DeviceChanges["remove"]>();
/** Books 1 and 2 were on the Kobo when it was last read. `current` says nothing
 * has changed since. */
const prepare = (
  working: Work | null,
  {
    current = true,
    statuses = {},
  }: { current?: boolean; statuses?: Record<number, SendStatus> } = {},
) => {
  const copies = [copyOf(1), copyOf(2)];
  vi.mocked(knownBooksOnDevice).mockReturnValue(current ? copies : undefined);
  return libraryRemoval({
    writable: kobo(),
    working,
    contents: {
      isConnected: () => true,
      onDevice: new Map(copies.map((copy) => [copy.book_id, copy])),
    } as Partial<DeviceContents> as DeviceContents,
    transfers: { statuses } as Partial<Transfers> as Transfers,
    changes: { remove } as Partial<DeviceChanges> as DeviceChanges,
    onRemoved: () => {},
    refresh: async () => {},
  });
};
const question = () => vi.mocked(ask).mock.lastCall![0];
const choice = () => vi.mocked(message).mock.lastCall![0];
const LOSES =
  "Removing it there also removes the reading progress and highlights stored there.";

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(ask).mockResolvedValue(true);
  remove.mockResolvedValue([]);
});
afterEach(() => {
  vi.useRealTimers();
});

describe("during a send", () => {
  /** Book 3 has been sent, 4 is waiting and 5 couldn't be. */
  const statuses: Record<number, SendStatus> = {
    3: { stage: "sent" },
    4: { stage: "queued" },
    5: { stage: "failed", error: "Damaged" },
  };

  it("offers a known copy, and removes it before the library's", async () => {
    vi.mocked(message).mockResolvedValue("Library and Kobo");
    const removal = await prepare("sending", { statuses })(bookIds(1));
    expect(choice()).toBe(
      `Remove 1 book from your library? One selected book has a copy on your Kobo. ${LOSES}`,
    );
    expect(booksOnDevice).not.toHaveBeenCalled();
    expect(removal!.starting).toBe("Waiting for your Kobo…");

    const send = later<[]>();
    remove.mockReturnValue(send.promise);
    const done = removal!.run(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(remove.mock.lastCall![1]).toEqual(["file:1"]);
    expect(removeBooks).not.toHaveBeenCalled();
    send.resolve([]);
    await done;
    expect(vi.mocked(removeBooks).mock.lastCall![0]).toEqual([1]);
  });

  it("says when books being sent may already be there", async () => {
    const removal = await prepare("sending", { statuses })(bookIds(3));
    expect(question()).toBe(
      "Remove 1 book from your library? Parallax couldn't check whether it has a copy on your Kobo. Any copy there will stay. To remove it too, cancel and try again later.",
    );
    await removal!.run(() => {});
    expect(remove).not.toHaveBeenCalled();
    await prepare("sending", { statuses })(bookIds(3, 4));
    expect(question()).toContain("check whether they have copies on");
    await prepare("sending", { statuses })(bookIds(3, 4, 6));
    expect(question()).toContain("check whether 2 of them have copies on");
  });

  it("asks plainly about books the current list shows aren't there", async () => {
    await prepare("sending", { statuses })(bookIds(5, 6));
    expect(question()).toBe("Remove 2 books from your library?");
  });

  it("offers the known copies among others", async () => {
    vi.mocked(message).mockResolvedValue("Library Only");
    const removal = await prepare("sending", { statuses })(bookIds(1, 3, 6));
    expect(choice()).toBe(
      `Remove 3 books from your library? One selected book has a copy on your Kobo. ${LOSES} Parallax couldn't check whether 1 other book has a copy there. If it does, that copy will stay.`,
    );
    await removal!.run(() => {});
    expect(remove).not.toHaveBeenCalled();
    await prepare("sending", { statuses })(bookIds(1, 2, 3, 4));
    expect(choice()).toContain(
      "check whether 2 other books have copies there. Any they have will stay.",
    );
  });

  it("vouches for no others once the last reading is out of date", async () => {
    vi.mocked(message).mockResolvedValue(undefined as never);
    // 5 couldn't be sent and 6 isn't part of it, but either may have come from
    // the Kobo since.
    await prepare("sending", { statuses, current: false })(bookIds(5, 6));
    expect(question()).toContain("check whether they have copies on your Kobo");
    await prepare("sending", { statuses, current: false })(bookIds(1, 6));
    expect(choice()).toContain("One selected book has a copy on your Kobo.");
    expect(choice()).toContain("check whether 1 other book has a copy there");
  });
});

it("stops waiting for a Kobo that's slow to answer", async () => {
  const copies = later<OnDevice[]>();
  vi.mocked(booksOnDevice).mockReturnValue(copies.promise);
  const removal = prepare(null, { current: false })(bookIds(6));
  await vi.advanceTimersByTimeAsync(PATIENCE - 1);
  expect(ask).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(question()).toContain("couldn't check whether it has a copy");
  // An answer after the question was put doesn't change what was agreed to.
  copies.resolve([copyOf(6)]);
  await (await removal)!.run(() => {});
  expect(remove).not.toHaveBeenCalled();
});

it("says so when the Kobo can't be read", async () => {
  vi.mocked(booksOnDevice).mockRejectedValue("Damaged database");
  await prepare(null, { current: false })(bookIds(6));
  expect(question()).toContain("couldn't check whether it has a copy");
});

it("goes by what the Kobo answers, during a removal too", async () => {
  vi.mocked(booksOnDevice).mockResolvedValue([copyOf(1)]);
  await prepare("removing")(bookIds(1));
  expect(choice()).toContain("One selected book has a copy on your Kobo.");
  vi.mocked(booksOnDevice).mockResolvedValue([]);
  await prepare("removing")(bookIds(1));
  expect(question()).toBe("Remove 1 book from your library?");
});
