import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { readCache } from "../readCache";
import type { DeviceInfo, MetadataEdit, RuleDraft } from "./bindings";
import {
  changeCollections,
  listCollections,
  rulesApply,
  rulesList,
  rulesPreview,
  rulesSave,
} from "./collections";
import { searchCovers } from "./covers";
import {
  deviceBooks,
  deviceHistory,
  ejectDevice,
  listDevices,
  removeFromDevice,
  tidyDevice,
} from "./devices";
import { importBooks } from "./imports";
import { listBooks, updateBook } from "./library";
import { allSettings, setSetting } from "./settings";
import { sendBooks, updateBooks } from "./transfers";
import { bookId, bookIds, contentIds, deviceAddress } from "../dev/ids";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

describe("API read caching", () => {
  beforeEach(() => {
    readCache.clear();
    vi.mocked(invoke).mockReset().mockResolvedValue([]);
  });

  it("deduplicates library reads and invalidates metadata and cover searches after edits", async () => {
    await Promise.all([listBooks(), listBooks()]);
    await searchCovers(bookId(1));
    await updateBook(bookId(1), {} as MetadataEdit);
    await listBooks();
    await searchCovers(bookId(1));
    expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
      "library_list",
      "cover_search",
      "library_update",
      "library_list",
      "cover_search",
    ]);
  });

  it.each([
    ["send", () => sendBooks(deviceAddress("a"), bookIds(1))],
    ["update", () => updateBooks(deviceAddress("a"), bookIds(1))],
    ["remove", () => removeFromDevice(deviceAddress("a"), contentIds("id"))],
    ["collections", () => changeCollections(deviceAddress("a"), [])],
    ["rules", () => rulesApply(deviceAddress("a"))],
    ["tidy", () => tidyDevice(deviceAddress("a"))],
    ["eject", () => ejectDevice(deviceAddress("a"))],
  ])("invalidates all related device reads after %s", async (_name, mutate) => {
    await deviceBooks(deviceAddress("a"));
    await deviceBooks(deviceAddress("b"));
    await listCollections(deviceAddress("a"));
    await deviceHistory(deviceAddress("a"));
    await mutate();
    await deviceBooks(deviceAddress("a"));
    await deviceBooks(deviceAddress("b"));
    await listCollections(deviceAddress("a"));
    await deviceHistory(deviceAddress("a"));
    const calls = vi.mocked(invoke).mock.calls;
    expect(
      calls.filter(
        ([command, args]) =>
          command === "device_books" &&
          (args as Record<string, unknown> | undefined)?.mount === "a",
      ),
    ).toHaveLength(2);
    expect(
      calls.filter(
        ([command, args]) =>
          command === "device_books" &&
          (args as Record<string, unknown> | undefined)?.mount === "b",
      ),
    ).toHaveLength(1);
    expect(
      calls.filter(([command]) => command === "list_collections"),
    ).toHaveLength(2);
    expect(
      calls.filter(([command]) => command === "device_history"),
    ).toHaveLength(2);
  });

  it("saves settings in the order they changed, and reads them after", async () => {
    let release!: () => void;
    vi.mocked(invoke).mockImplementation((command, args) =>
      (args as { value?: string } | undefined)?.value === "first"
        ? new Promise((_, reject) => (release = () => reject("busy")))
        : Promise.resolve(command),
    );
    const names = () =>
      vi
        .mocked(invoke)
        .mock.calls.map(([command, args]) =>
          command === "setting_set"
            ? (args as { value: string }).value
            : command,
        );
    const first = setSetting("saved_searches", "first");
    const second = setSetting("saved_searches", "second");
    const reading = allSettings();
    await vi.waitFor(() => expect(names()).toEqual(["first"]));
    release();
    // A refused save doesn't hold up the ones after it.
    await expect(first).rejects.toBe("busy");
    await Promise.all([second, reading]);
    expect(names()).toEqual(["first", "second", "settings_all"]);
  });

  it("invalidates even when a write fails partway", async () => {
    await deviceBooks(deviceAddress("a"));
    vi.mocked(invoke).mockRejectedValueOnce(new Error("partial failure"));
    await expect(sendBooks(deviceAddress("a"), bookIds(1))).rejects.toThrow(
      "partial failure",
    );
    await deviceBooks(deviceAddress("a"));
    expect(
      vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === "device_books"),
    ).toHaveLength(2);
  });

  it("refreshes device reads after a disconnect or a different serial on the same mount", async () => {
    let connected = [{ mount: "a", serial: "first" }] as DeviceInfo[];
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "list_devices" ? connected : [],
    );
    await listDevices();
    await deviceBooks(deviceAddress("a"));
    await listDevices();
    await deviceBooks(deviceAddress("a"));
    expect(
      vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === "device_books"),
    ).toHaveLength(1);
    connected = [];
    await listDevices();
    connected = [{ mount: "a", serial: "first" }] as DeviceInfo[];
    await listDevices();
    await deviceBooks(deviceAddress("a"));
    connected = [{ mount: "a", serial: "second" }] as DeviceInfo[];
    await listDevices();
    await deviceBooks(deviceAddress("a"));
    expect(
      vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === "device_books"),
    ).toHaveLength(3);
  });

  it("discards device data when detection fails", async () => {
    vi.mocked(invoke).mockResolvedValueOnce([{ mount: "a", serial: "first" }]);
    await listDevices();
    await deviceBooks(deviceAddress("a"));
    vi.mocked(invoke).mockRejectedValueOnce(new Error("detection failed"));
    await expect(listDevices()).rejects.toThrow("detection failed");
    await deviceBooks(deviceAddress("a"));
    expect(
      vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === "device_books"),
    ).toHaveLength(2);
  });

  it("invalidates rule previews after library and rule changes", async () => {
    await rulesList();
    await rulesPreview(deviceAddress("a"));
    await rulesSave(null, {} as RuleDraft);
    await rulesList();
    await rulesPreview(deviceAddress("a"));
    await importBooks(["book.epub"]);
    await rulesPreview(deviceAddress("a"));
    const calls = vi.mocked(invoke).mock.calls;
    expect(calls.filter(([command]) => command === "rules_list")).toHaveLength(
      2,
    );
    expect(
      calls.filter(([command]) => command === "rules_preview"),
    ).toHaveLength(3);
  });
});
