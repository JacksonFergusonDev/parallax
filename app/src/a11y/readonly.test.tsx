// @vitest-environment jsdom
// A Kobo that Parallax only reads from, and the notice that says so.
import { describe, expect, it } from "vitest";
import { violations } from "./axe";
import { renderApp } from "./mockApp";
import { activate, control, sleep } from "./testing";

describe("with a read-only Kobo", { timeout: 30_000 }, () => {
  it("has no axe violations", async () => {
    await renderApp("readonly");
    await control(/^Dune by/);
    await activate(await control(/^On Kobo/, '[role="tab"]'));
    await sleep(500);
    expect(await violations()).toEqual([]);
  });
});
