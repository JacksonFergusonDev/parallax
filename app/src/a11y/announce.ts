// Says things to screen readers without showing them. One helper, so progress
// and results are announced once and in the same way everywhere.
import { useEffect } from "react";
import { inHiddenTab } from "./layers";

/** Long enough for a new live region to be noticed before it's filled. */
const SETTLE_MS = 100;

/** VoiceOver ignores live regions outside an open modal dialog, so the region
 * lives in the newest one. */
function region(urgent: boolean) {
  const dialogs = [...document.querySelectorAll('[aria-modal="true"]')];
  const host =
    dialogs.filter((dialog) => !inHiddenTab(dialog)).at(-1) ?? document.body;
  const kind = urgent ? "assertive" : "polite";
  let found = host.querySelector<HTMLElement>(
    `:scope > [data-announcer="${kind}"]`,
  );
  if (!found) {
    found = document.createElement("div");
    found.className = "sr-only";
    found.dataset.announcer = kind;
    found.setAttribute("aria-live", kind);
    found.setAttribute("aria-atomic", "true");
    host.append(found);
  }
  return found;
}

const pending = new Map<boolean, number>();

export function announce(message: string, urgent = false) {
  const target = region(urgent);
  target.textContent = "";
  window.clearTimeout(pending.get(urgent));
  pending.set(
    urgent,
    window.setTimeout(() => (target.textContent = message), SETTLE_MS),
  );
}

/** Announces `message` whenever it changes; `delay` waits for typing to stop.
 * Pass a new `key` to say the same words again. */
export function useAnnounce(
  message: string | null | undefined,
  {
    urgent = false,
    delay = 0,
    key,
  }: { urgent?: boolean; delay?: number; key?: unknown } = {},
) {
  useEffect(() => {
    if (!message) return;
    const timer = window.setTimeout(() => announce(message, urgent), delay);
    return () => window.clearTimeout(timer);
  }, [message, urgent, delay, key]);
}
