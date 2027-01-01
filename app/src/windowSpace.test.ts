import { expect, it } from "vitest";
import { mainStyles } from "./design/testing";

// Under reduced motion every property gets a 0.01ms transition, so a spacer
// still has its old height when it's measured. jsdom can't show that.
it("never transitions the space standing in for rows", () => {
  expect(mainStyles).toMatch(
    /\[data-window-space\] \{\s*transition-property: none !important;/,
  );
});
