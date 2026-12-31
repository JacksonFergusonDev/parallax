// @vitest-environment jsdom
// Searching inside books before it's turned on, then while the books are read.
import { beforeAll, describe, expect, it } from "vitest";
import { violations } from "./axe";
import { isMac } from "../platform";
import { renderApp } from "./mockApp";
import {
  activate,
  control,
  openDialog,
  press,
  sleep,
  waitFor,
} from "./testing";

beforeAll(async () => {
  await renderApp("searchoff&indexing");
  await control(/^Dune by/);
});

const announced = () =>
  [...document.querySelectorAll("[data-announcer]")]
    .map((node) => node.textContent)
    .join(" ")
    .trim();

describe("Search inside books", { timeout: 30_000 }, () => {
  it("passes axe turned off and part way through, and says how reading goes", async () => {
    await press("f", {
      [isMac() ? "metaKey" : "ctrlKey"]: true,
      shiftKey: true,
    });
    const dialog = await openDialog();
    const on = await control("Turn on", "button", dialog);
    expect(announced()).toBe("");
    expect(await violations()).toEqual([]);

    await activate(on);
    const pause = await control("Pause indexing", "button", dialog);
    expect(dialog.contains(document.activeElement)).toBe(true);
    await waitFor(() => announced() || null);
    expect(announced()).toBe("Reading your books. Results may be incomplete.");
    expect(await violations()).toEqual([]);

    await activate(pause);
    await control("Resume indexing", "button", dialog);
    await sleep(200);
    expect(announced()).toBe("Indexing is paused.");
  });
});
