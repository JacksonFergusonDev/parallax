// Driving a rendered view from the keyboard or by accessible name, for the
// accessibility tests. See engineering/accessibility.md.
import { act } from "react";

(
  globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

export const sleep = (ms: number) =>
  act(() => new Promise<void>((done) => setTimeout(done, ms)));

/** Retries until `get` finds something; the mock backend answers slowly. */
export async function waitFor<T>(get: () => T | null | undefined): Promise<T> {
  for (let tries = 0; tries < 200; tries++) {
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

export const openDialog = () =>
  waitFor(() => {
    const all = document.querySelectorAll<HTMLElement>('[role="dialog"]');
    return all[all.length - 1];
  });
