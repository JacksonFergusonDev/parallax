// @vitest-environment jsdom
// First-run setup, step by step.
import { describe, expect, it } from "vitest";
import { violations } from "./axe";
import { renderApp } from "./mockApp";
import { activate, control, nameOf, sleep } from "./testing";

describe("first-run setup", { timeout: 30_000 }, () => {
  it("has no axe violations on any step, and each step takes the keyboard", async () => {
    await renderApp("setup");
    await control(/./);
    const seen: string[] = [];
    for (let step = 0; step < 10; step++) {
      await sleep(400);
      expect(await violations()).toEqual([]);
      const heading = document.querySelector(".setup-title");
      if (!heading) break;
      // The first step is where the window opens; later ones move to their title.
      if (seen.length) expect(document.activeElement).not.toBe(document.body);
      seen.push(nameOf(heading));
      const next = document.querySelector<HTMLButtonElement>(
        "button.primary:not(:disabled)",
      );
      if (!next) break;
      await activate(next);
    }
    expect(seen.length).toBeGreaterThan(2);
  });
});
