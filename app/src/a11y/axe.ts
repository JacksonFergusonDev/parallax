// axe-core for Vitest's jsdom. Point `violations` at any rendered view; see
// engineering/accessibility.md.
import axe from "axe-core";

/** Rules turned off because they can't give an answer in jsdom.
 *
 * Others that need layout are left on but can't fail here either, such as
 * scrollable-region-focusable and focus or target-size checks. axe's
 * experimental rules, label-content-name-mismatch among them, don't run at
 * all. Check those in a browser. */
const JSDOM_RULES = {
  // jsdom computes no styles or layout. design/design.test.ts checks the
  // contrast of every palette instead.
  "color-contrast": { enabled: false },
};

/** Findings accepted on particular elements, each with its reason. */
const EXCEPTIONS: { rule: string; matches: string; reason: string }[] = [
  {
    rule: "region",
    matches: '[role="tabpanel"]',
    reason:
      "A main window tab panel holds landmarks (main, navigation, footer), so it can't be one. axe counts its label as content outside them.",
  },
];

/** What axe finds wrong under `root`, one readable line per element. */
export async function violations(
  root: Element | Document = document,
): Promise<string[]> {
  if (!document.documentElement.lang) document.documentElement.lang = "en";
  if (!document.title) document.title = "Parallax";
  // axe takes a while; a view still loading meanwhile isn't the test's act().
  const globals = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const acting = globals.IS_REACT_ACT_ENVIRONMENT;
  globals.IS_REACT_ACT_ENVIRONMENT = false;
  const results = await axe
    .run(root as Element, {
      rules: JSDOM_RULES,
      resultTypes: ["violations"],
      elementRef: true,
    })
    .finally(() => (globals.IS_REACT_ACT_ENVIRONMENT = acting));
  return results.violations.flatMap((v) =>
    v.nodes
      .filter(
        (node) =>
          !EXCEPTIONS.some(
            (e) => e.rule === v.id && node.element?.matches(e.matches),
          ),
      )
      .map(
        (node) =>
          `${v.id}: ${v.help} at ${node.target.join(" ")} ${node.html.slice(0, 120)}`,
      ),
  );
}
