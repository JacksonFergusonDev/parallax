// @ts-expect-error Node types are not part of the browser application.
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// Under reduced motion every property gets a 0.01ms transition, so a spacer
// still has its old height when it's measured. jsdom can't show that.
it("never transitions the space standing in for rows", () => {
  const css: string = readFileSync(
    new URL("./styles.css", import.meta.url),
    "utf8",
  );
  expect(css).toMatch(
    /\[data-window-space\] \{\s*transition-property: none !important;/,
  );
});
