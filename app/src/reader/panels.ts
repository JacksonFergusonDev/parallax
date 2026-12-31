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

const CONTROLS = "button, summary, a[href]";

/** The control the keyboard put the focus on. One the mouse reached, or that a
 * script moved to after a click, doesn't take Space from the page. */
let keyboardFocus: EventTarget | null = null;
let keyboardLast = true;
/** Follows which of the two is being used; each page frame needs it too. */
export function trackFocus(doc: Document) {
  doc.addEventListener("keydown", () => (keyboardLast = true), true);
  doc.addEventListener(
    "pointerdown",
    () => {
      keyboardLast = false;
      keyboardFocus = null;
    },
    true,
  );
  doc.addEventListener(
    "focusin",
    (event) => (keyboardFocus = keyboardLast ? event.target : null),
    true,
  );
}
if (typeof document !== "undefined") trackFocus(document);

/** After going somewhere from a panel, the keyboard is back on the page. */
export function focusReading() {
  const book = element("book");
  book.tabIndex = -1;
  book.focus({ preventScroll: true });
}

/** Lets go of a button the mouse left focused, so that the Space turning the
 * page doesn't press it too. */
export function releaseControl(key: string, target: Element | null) {
  if (key === " ") target?.closest?.<HTMLElement>(CONTROLS)?.blur();
}

/** Puts the keyboard at the panel's current entry, or its first control. A
 * panel opened with the mouse leaves the focus alone, so Space still turns. */
export function focusInto(panel: HTMLElement) {
  if (!keyboardLast) return;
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
 * Space presses a button reached by keyboard, and up, down and page keys
 * scroll a panel. */
export function keptByControl(
  action: Key,
  key: string,
  target: Element | null,
) {
  if (!target?.closest) return false;
  const control = key === " " && target.closest(CONTROLS);
  if (control) return control === keyboardFocus;
  return (
    (action === "next" || action === "previous") &&
    !!target.closest("#toc, #notes, #search, #settings, #footnote, #dictionary")
  );
}
