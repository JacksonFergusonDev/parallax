// @vitest-environment jsdom
// Rows and headings of different heights. jsdom has no layout, so this gives
// it a small one: a block stack where each element says how tall it is.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BookRows } from "./BookWindow";

const VIEW = 700;
const ROW = 64;
const TALL = 74;

const ownHeight = (element: Element) =>
  element.getAttribute("data-h") ?? (element as HTMLElement).style.height;

/** Where everything is, worked out in one pass and kept until the page
 * changes. Measuring every row from scratch, as the list does at each step,
 * made these sweeps too slow for a busy machine. */
let layout: Map<Element, { top: number; height: number }> | null = null;
/** Hears of changes as soon as it's asked, as a browser's layout does. */
const changes = new MutationObserver(() => (layout = null));

function laidOut(element: Element) {
  if (changes.takeRecords().length) layout = null;
  if (!layout) {
    const places = (layout = new Map());
    const place = (e: Element, top: number): number => {
      let height = 0;
      for (const child of e.children) height += place(child, top + height);
      const own = ownHeight(e);
      if (own) height = parseFloat(own);
      places.set(e, { top, height });
      return height;
    };
    place(view.querySelector(".scroll")!, 0);
  }
  return layout.get(element)!;
}
const heightOf = (element: Element) => laidOut(element).height;
/** Where an element's top is in the scroller's content. */
const offsetOf = (element: Element) => laidOut(element).top;

let view: HTMLDivElement;
let root: Root;
let errors: unknown[];
/** Makes every row another height each time the list is measured. */
let fickle: boolean;

beforeEach(() => {
  (
    globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
  ).IS_REACT_ACT_ENVIRONMENT = true;
  errors = [];
  fickle = false;
  let measurements = 0;
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(
    function (this: Element) {
      return this.matches(".scroll") ? heightOf(this) : 0;
    },
  );
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(
    function (this: Element) {
      return this.matches(".scroll") ? VIEW : 0;
    },
  );
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      const scroller = this.closest(".scroll")!;
      const top =
        this === scroller ? 0 : offsetOf(this) - (scroller.scrollTop ?? 0);
      let height = heightOf(this);
      // The list reads where its scroller is once each time it measures.
      if (this === scroller) measurements++;
      else if (fickle && this.matches(".list-row"))
        height += (measurements % 3) * 10;
      return { top, height } as DOMRect;
    },
  );
  view = document.body.appendChild(document.createElement("div"));
  changes.observe(view, {
    childList: true,
    subtree: true,
    attributeFilter: ["data-h", "style"],
  });
  root = createRoot(view, { onUncaughtError: (e) => errors.push(e) });
});

afterEach(async () => {
  await act(async () => root.unmount());
  changes.disconnect();
  layout = null;
  view.remove();
  vi.restoreAllMocks();
});

interface Item {
  id: number;
  height: number;
}

const list = (count: number, tall: (i: number) => boolean): Item[] =>
  Array.from({ length: count }, (_, i) => ({
    id: i,
    height: tall(i) ? TALL : ROW,
  }));

async function show(
  groups: { name: string | null; members: Item[]; heading?: number }[],
  keep: number | null = null,
) {
  await act(async () =>
    root.render(
      <div className="scroll">
        <BookRows
          groups={groups}
          keyOf={(item: Item) => item.id}
          size={groups.reduce((sum, g) => sum + g.members.length, 0)}
          keep={keep}
          heading={
            groups.some((g) => g.heading)
              ? (g) => (
                  <div
                    className="series-row"
                    data-h={groups.find((x) => x.name === g.name)!.heading}
                  />
                )
              : undefined
          }
          render={(item) => (
            <button
              key={item.id}
              className="list-row"
              data-id={item.id}
              data-h={item.height}
            />
          )}
        />
      </div>,
    ),
  );
}

const scroller = () => view.querySelector<HTMLElement>(".scroll")!;
/** Scrolls as far as asked, or to the end, as a browser would. */
const scrollTo = (top: number) =>
  act(async () => {
    scroller().scrollTop = Math.max(
      0,
      Math.min(top, heightOf(scroller()) - VIEW),
    );
    scroller().dispatchEvent(new Event("scroll"));
  });
const rows = () => [...view.querySelectorAll<HTMLElement>(".list-row")];
/** The rows on screen, with where each is. */
const onScreen = () =>
  rows()
    .map((r) => ({
      id: Number(r.dataset.id),
      top: r.getBoundingClientRect().top,
      height: heightOf(r),
    }))
    .filter((r) => r.top + r.height > 0 && r.top < VIEW);

/** No errors, rows fill the screen and follow on from each other. */
function expectFilled(count: number) {
  expect(errors).toEqual([]);
  const shown = onScreen();
  expect(shown.length).toBeGreaterThan(0);
  expect(shown.length).toBeLessThan(count);
  shown.slice(1).forEach((r, i) => {
    expect(r.id).toBe(shown[i].id + 1);
  });
  if (shown.at(-1)!.id < count - 1)
    expect(shown.at(-1)!.top + shown.at(-1)!.height).toBeGreaterThanOrEqual(
      VIEW,
    );
  expect(rows().length).toBeLessThan(80);
}

describe("rows of different heights", () => {
  it("settles at every offset across one tall row", async () => {
    await show([{ name: null, members: list(500, (i) => i === 150) }]);
    for (let y = 150 * ROW - 2200; y < 150 * ROW + 1600; y += 7) {
      await scrollTo(y);
      expectFilled(500);
    }
  });

  it("settles with several tall rows, the first among them", async () => {
    await show([
      { name: null, members: list(500, (i) => i % 3 === 0 || i === 1) },
    ]);
    for (let y = 0; y < 500 * TALL; y += 397) {
      await scrollTo(y);
      expectFilled(500);
    }
    for (let y = 500 * TALL; y >= 0; y -= 131) {
      await scrollTo(y);
      expectFilled(500);
    }
    // Every row has been seen, so the space stands in for them exactly.
    expect(heightOf(scroller())).toBe(
      list(500, (i) => i % 3 === 0 || i === 1).reduce(
        (sum, i) => sum + i.height,
        0,
      ),
    );
  });

  // One sweep down the whole list, in quarters: in one test its many steps ran
  // past the time limit on a busy machine.
  it.each([0, 1, 2, 3])("settles across headings that wrap (%i)", async (q) => {
    const groups = Array.from({ length: 60 }, (_, g) => ({
      name: `Series ${g}`,
      heading: g % 4 === 1 ? 58 : 36,
      members: list(8, () => false).map((x) => ({ ...x, id: g * 8 + x.id })),
    }));
    await show(groups);
    const steps = Math.ceil((60 * (36 + 8 * ROW)) / 53);
    const quarter = Math.ceil(steps / 4);
    for (let i = q * quarter; i < Math.min(steps, (q + 1) * quarter); i++) {
      await scrollTo(i * 53);
      expect(errors).toEqual([]);
      expect(onScreen().length).toBeGreaterThan(0);
    }
  });

  it("keeps what's on screen still while heights above turn out different", async () => {
    await show([{ name: null, members: list(800, (i) => i % 5 === 0) }]);
    // Land far down, then scroll up through rows never measured.
    await scrollTo(600 * ROW);
    for (let step = 0; step < 150; step++) {
      const before = onScreen()[3];
      await scrollTo(scroller().scrollTop - 100);
      const after = rows().find((r) => r.dataset.id === String(before.id))!;
      expect(after.getBoundingClientRect().top).toBe(before.top + 100);
    }
  });

  it("stays at the end when rows there turn out taller", async () => {
    await show([{ name: null, members: list(500, (i) => i >= 420) }]);
    await scrollTo(Infinity);
    expect(rows().at(-1)!.dataset.id).toBe("499");
    expect(scroller().scrollTop).toBe(heightOf(scroller()) - VIEW);
    // Scrolling up from there goes up, rather than back to the end.
    const top = scroller().scrollTop - 300;
    await scrollTo(top);
    expect(heightOf(scroller()) - VIEW - scroller().scrollTop).toBeGreaterThan(
      0,
    );
  });

  it("gives up rather than loop when a height never stays put", async () => {
    fickle = true;
    await show([{ name: null, members: list(500, () => false) }]);
    await scrollTo(100);
    expect(errors).toEqual([]);
    expect(rows().length).toBeGreaterThan(0);
  });

  it("keeps the one selected row drawn when it's off screen", async () => {
    await show([{ name: null, members: list(500, () => false) }], 2);
    await scrollTo(400 * ROW);
    expect(rows().some((r) => r.dataset.id === "2")).toBe(true);
  });
});
