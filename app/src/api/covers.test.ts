import { describe, expect, it, vi } from "vitest";
import type { DeviceBook } from "./bindings";
import { deviceCoverPath, deviceCoverSrc } from "./covers";
import type { Book } from "./library";

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (path: string) => `asset:${path}`,
}));

describe("device cover URLs", () => {
  const device = { cover: "/cache/kobo-cover.jpg" } as DeviceBook;
  const library = {
    cover: "/library/cover.jpg",
    modified_at: "2026-10-31",
  } as Book;

  it("uses the Kobo thumbnail without a library copy", () => {
    expect(deviceCoverSrc(device)).toBe("asset:/cache/kobo-cover.jpg");
  });

  it("uses the library art and its colour-sorting path for linked books", () => {
    for (const book of [library, { ...library, format: "cbz" } as Book]) {
      expect(deviceCoverPath(device, book)).toBe("/library/cover.jpg");
      expect(deviceCoverSrc(device, book)).toBe(
        "asset:/library/cover.jpg?v=2026-10-31",
      );
      expect(deviceCoverSrc(device, { ...book, cover: null })).toBe(
        "asset:/cache/kobo-cover.jpg",
      );
    }
  });

  it("falls back to the library and handles books with no available cover", () => {
    expect(deviceCoverSrc({ cover: null } as DeviceBook, library)).toBe(
      "asset:/library/cover.jpg?v=2026-10-31",
    );
    expect(deviceCoverSrc({} as DeviceBook)).toBeNull();
  });
});
