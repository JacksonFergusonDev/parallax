// The reader's side panels and where the keyboard goes with them.
import type { Key } from "./paging";

const PANELS = {
  contents: ["contents", "toc"],
  notes: ["notes-button", "notes"],
  search: ["find", "search"],
  appearance: ["appearance", "settings"],
} as const;
export type PanelName = keyof typeof PANELS;

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Puts the keyboard at the panel's current entry, or its first control. */
export function focusInto(panel: HTMLElement) {
  const first =
    panel.querySelector<HTMLElement>('[aria-current]:not([aria-current=""])') ??
    [
      ...panel.querySelectorAll<HTMLElement>("input, select, button, textarea"),
    ].find(
      (item) =>
        !(item as HTMLButtonElement).disabled &&
        item.tabIndex >= 0 &&
        !item.closest("[hidden]"),
    );
  if (first) first.focus();
  else {
    panel.tabIndex = -1;
    panel.focus();
  }
}

export function setUpPanels(onOpen: (name: PanelName) => void) {
  const panels = Object.fromEntries(
    Object.entries(PANELS).map(([name, [button, panel]]) => [
      name,
      { button: element(button), panel: element(panel) },
    ]),
  ) as Record<PanelName, { button: HTMLElement; panel: HTMLElement }>;
  const close = () => {
    for (const { button, panel } of Object.values(panels)) {
      // The keyboard goes back to the button that opened the panel.
      if (!panel.hidden && panel.contains(document.activeElement))
        button.focus();
      panel.hidden = true;
      button.setAttribute("aria-expanded", "false");
    }
  };
  const open = (name: PanelName) => {
    close();
    const { panel, button } = panels[name];
    panel.hidden = false;
    button.setAttribute("aria-expanded", "true");
    onOpen(name);
    // Search focuses its own field.
    if (name !== "search") focusInto(panel);
  };
  for (const [name, { button, panel }] of Object.entries(panels)) {
    button.addEventListener("click", () => {
      if (panel.hidden) open(name as PanelName);
      else close();
    });
  }
  return { close, open };
}
export type Panels = ReturnType<typeof setUpPanels>;

/** Whether a key press belongs to what has focus rather than turning pages:
 * Space presses a button, and up, down and page keys scroll a panel. */
export function keptByControl(
  action: Key,
  key: string,
  target: Element | null,
) {
  if (!target?.closest) return false;
  if (key === " " && target.closest("button, summary, a[href]")) return true;
  return (
    (action === "next" || action === "previous") &&
    !!target.closest("#toc, #notes, #search, #settings, #footnote")
  );
}
