import { describe, expect, it } from "vitest";
import { nextBookPos } from "./bookNav";

describe("nextBookPos", () => {
  it("moves in 2D across a single cover grid and clamps at edges", () => {
    // 10 items in 4 columns:
    // [0, 1, 2, 3]
    // [4, 5, 6, 7]
    // [8, 9]
    const counts = [10];
    expect(
      nextBookPos(counts, { section: 0, index: 0 }, 4, "grid", "ArrowRight"),
    ).toEqual({
      section: 0,
      index: 1,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 0 }, 4, "grid", "ArrowLeft"),
    ).toEqual({
      section: 0,
      index: 0,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 2 }, 4, "grid", "ArrowDown"),
    ).toEqual({
      section: 0,
      index: 6,
    });
    // Row 1 col 3 -> partial last row clamps to index 9.
    expect(
      nextBookPos(counts, { section: 0, index: 7 }, 4, "grid", "ArrowDown"),
    ).toEqual({
      section: 0,
      index: 9,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 9 }, 4, "grid", "ArrowUp"),
    ).toEqual({
      section: 0,
      index: 5,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 5 }, 4, "grid", "Home"),
    ).toEqual({
      section: 0,
      index: 0,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 0 }, 4, "grid", "End"),
    ).toEqual({
      section: 0,
      index: 9,
    });
  });

  it("moves across multiple series shelves preserving columns", () => {
    // Shelf 0: 5 items in 3 cols -> [0, 1, 2], [3, 4]
    // Shelf 1: 4 items in 3 cols -> [0, 1, 2], [3]
    const counts = [5, 4];
    expect(
      nextBookPos(counts, { section: 0, index: 4 }, 3, "grid", "ArrowRight"),
    ).toEqual({
      section: 1,
      index: 0,
    });
    expect(
      nextBookPos(counts, { section: 1, index: 0 }, 3, "grid", "ArrowLeft"),
    ).toEqual({
      section: 0,
      index: 4,
    });
    // From shelf 0 last row col 1 -> shelf 1 row 0 col 1.
    expect(
      nextBookPos(counts, { section: 0, index: 4 }, 3, "grid", "ArrowDown"),
    ).toEqual({
      section: 1,
      index: 1,
    });
    // From shelf 1 row 0 col 2 -> shelf 0 last row clamped to col 1 (index 4).
    expect(
      nextBookPos(counts, { section: 1, index: 2 }, 3, "grid", "ArrowUp"),
    ).toEqual({
      section: 0,
      index: 4,
    });
    expect(
      nextBookPos(counts, { section: 0, index: 1 }, 3, "grid", "End"),
    ).toEqual({
      section: 1,
      index: 3,
    });
  });

  it("moves vertically in list mode and ignores Left/Right", () => {
    const counts = [3, 2];
    expect(
      nextBookPos(counts, { section: 0, index: 1 }, 1, "list", "ArrowLeft"),
    ).toBeNull();
    expect(
      nextBookPos(counts, { section: 0, index: 1 }, 1, "list", "ArrowRight"),
    ).toBeNull();
    expect(
      nextBookPos(counts, { section: 0, index: 2 }, 1, "list", "ArrowDown"),
    ).toEqual({
      section: 1,
      index: 0,
    });
    expect(
      nextBookPos(counts, { section: 1, index: 0 }, 1, "list", "ArrowUp"),
    ).toEqual({
      section: 0,
      index: 2,
    });
    expect(
      nextBookPos(counts, { section: 1, index: 1 }, 1, "list", "Home"),
    ).toEqual({
      section: 0,
      index: 0,
    });
  });
});
