import { describe, expect, it } from "vitest";
import { describeRepairs, groupFindings } from "./checks";
import { bookIds } from "./dev/ids";

describe("groupFindings", () => {
  it("puts problems before notes in a fixed order", () => {
    const groups = groupFindings([
      { check: "embedded_fonts", book_ids: bookIds(1), detail: "" },
      { check: "small_cover", book_ids: bookIds(2), detail: "500×750" },
      { check: "series_gap", book_ids: bookIds(3, 4), detail: "X: #2 missing" },
      { check: "drm", book_ids: bookIds(5), detail: "" },
      { check: "small_cover", book_ids: bookIds(6), detail: "600×900" },
    ]);
    expect(groups.map((g) => [g.kind, g.findings.length])).toEqual([
      ["drm", 1],
      ["small_cover", 2],
      ["series_gap", 1],
      ["embedded_fonts", 1],
    ]);
  });
});

describe("describeRepairs", () => {
  it("says what a repair does, and what it can't", () => {
    expect(
      describeRepairs({ covers: 1, paths: 1200, unlinked: 1, remaining: 0 }),
    ).toBe(
      "The cover page will show the book's cover again. 1,200 links or pictures will point to the right place. 1 link to missing pages will become plain text",
    );
    expect(
      describeRepairs({ covers: 0, paths: 0, unlinked: 0, remaining: 1 }),
    ).toBe("1 picture isn't in the book and can't be brought back");
  });
});
