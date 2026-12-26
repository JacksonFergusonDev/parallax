// Driving a rendered view from the keyboard or by accessible name, for the
// accessibility tests. See engineering/accessibility.md.
import { act } from "react";

(
  globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

export const sleep = (ms: number) =>
  act(() => new Promise<void>((done) => setTimeout(done, ms)));

/** Retries until `get` finds something; the mock backend answers slowly. */
export async function waitFor<T>(
  get: () => T | null | undefined,
  tries = 200,
): Promise<T> {
  for (; tries > 0; tries--) {
    const found = get();
    if (found) return found;
    await sleep(25);
  }
  throw new Error(`timed out waiting for ${get}`);
}

/** The name a screen reader would give a control, near enough for tests. */
export const nameOf = (element: Element) =>
  (element.getAttribute("aria-label") ?? element.textContent ?? "").trim();

/** The control named `name`, outside anything hidden. */
export function control(
  name: string | RegExp,
  selector = "button",
  within: ParentNode = document,
) {
  return waitFor(() =>
    [...within.querySelectorAll<HTMLElement>(selector)].find(
      (item) =>
        !item.closest("[hidden]") &&
        !(item as HTMLButtonElement).disabled &&
        (typeof name === "string"
          ? nameOf(item) === name
          : name.test(nameOf(item))),
    ),
  );
}

/** Focuses and activates, as Return does on a focused control. */
export async function activate(element: HTMLElement) {
  await act(async () => {
    element.focus();
    element.click();
  });
}

/** A key press on whatever has focus. */
export async function press(key: string, init: KeyboardEventInit = {}) {
  await act(async () => {
    (document.activeElement ?? document.body).dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
  });
  await sleep(0);
}

/** jsdom never loads images, so anything waiting to measure one would wait for
 * good. Every image "loads", at a good cover's size. */
export function loadImages() {
  const proto = HTMLImageElement.prototype;
  Object.defineProperties(proto, {
    naturalWidth: { get: () => 1600 },
    naturalHeight: { get: () => 2400 },
    src: {
      get(this: HTMLImageElement) {
        return this.getAttribute("src") ?? "";
      },
      set(this: HTMLImageElement, value: string) {
        this.setAttribute("src", value);
        setTimeout(() => this.dispatchEvent(new Event("load")));
      },
    },
  });
}

/** Words a view shows while it's still fetching what it's for. */
const LOADING =
  /Looking |Looking up|Checking|Searching|Finishing|Reading folders|Upscaling…/;

/** The open dialog once it shows its results, not just that it's working. */
export const settled = () =>
  waitFor(() => {
    const all = document.querySelectorAll<HTMLElement>('[role="dialog"]');
    const dialog = all[all.length - 1];
    return dialog &&
      !LOADING.test(dialog.textContent ?? "") &&
      !dialog.querySelector("[data-hold-escape]")
      ? dialog
      : null;
  }, 800);

export const openDialog = () =>
  waitFor(() => {
    const all = document.querySelectorAll<HTMLElement>('[role="dialog"]');
    return all[all.length - 1];
  });
