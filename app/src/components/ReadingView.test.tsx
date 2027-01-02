// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReadingStats } from "../api/bindings";
import { peekSavedReadingStats } from "../api/reading";
import { ReadingView } from "./ReadingView";
import { deviceSerial, koReaderBookId } from "../dev/ids";

vi.mock("../api/covers", () => ({ coverSrc: vi.fn() }));
vi.mock("../api/reading", () => ({
  peekSavedReadingStats: vi.fn(),
  refreshReadingStats: vi.fn(),
  savedReadingStats: vi.fn(),
}));

describe("ReadingView", () => {
  let root: Root;
  let host: HTMLDivElement;

  beforeEach(() => {
    host = document.createElement("div");
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
  });

  function renderStats(koreader?: ReadingStats["koreader"]) {
    vi.mocked(peekSavedReadingStats).mockReturnValue({
      device_serial: deviceSerial("test"),
      taken_at: "2026-11-01T00:00:00Z",
      stats: {
        device_model: "Kobo Libra 2",
        total_secs: 3600,
        books_on_device: 1,
        reading: [],
        finished: [],
        most_time: [],
        ...(koreader === undefined ? {} : { koreader }),
      },
    });
    act(() => root.render(<ReadingView mount={null} library={[]} active />));
  }

  it("shows a saved snapshot from before KOReader stats were introduced", () => {
    renderStats();
    expect(host.textContent).toContain("Time read");
    expect(host.textContent).not.toContain("KOReader");
  });

  it("keeps KOReader history separate and shows books without library matches", () => {
    renderStats({
      status: "available",
      total_secs: 7200,
      books: [
        {
          id: koReaderBookId(1),
          title: "Gone from the device",
          authors: null,
          time_secs: 7200,
          last_open: null,
          library_book_id: null,
        },
      ],
    });
    const section = [...host.querySelectorAll("section")].find((item) =>
      item.textContent.includes("KOReader"),
    );
    expect(section?.textContent).toContain("2.0 h read across 1 book");
    expect(section?.textContent).toContain("Gone from the device");
    expect(host.querySelector(".stat-tiles")?.textContent).toContain("1.0 h");
    expect(host.querySelector(".stat-tiles")?.textContent).not.toContain(
      "2.0 h",
    );
  });
});
