// @vitest-environment jsdom
// What a connected Kindle shows.
import { describe, expect, it } from "vitest";
import { violations } from "./axe";
import { renderApp } from "./mockApp";
import { activate, control, openDialog, press, sleep } from "./testing";

describe("with a Kindle", { timeout: 30_000 }, () => {
  it("has no axe violations in its view or its About dialog", async () => {
    await renderApp("kindle");
    await control(/^Dune by/);
    await activate(await control(/^On Kindle/, '[role="tab"]'));
    await sleep(500);
    expect(await violations()).toEqual([]);
    await activate(await control(/About this Kindle/));
    await openDialog();
    await sleep(400);
    expect(await violations()).toEqual([]);
    await press("Escape");
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});
