// Every modal window: its name, focus moving in and coming back, Tab staying
// inside and Escape closing it. See engineering/accessibility.md.
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FormEventHandler,
  type KeyboardEventHandler,
  type ReactNode,
} from "react";
import { isTopLayer, pushLayer, type Layer } from "../a11y/layers";

interface Props {
  /** The dialog's name, usually its heading. */
  label: string;
  className?: string;
  /** Closes on Escape and a click outside; null while it can't be closed.
   * Escape alone also waits for any [data-hold-escape] inside to go. */
  onClose: (() => void) | null;
  /** False keeps a click outside from closing it. */
  backdropCloses?: boolean;
  /** Renders the window as a form. */
  onSubmit?: FormEventHandler<HTMLFormElement>;
  /** Keys of the dialog's own, besides Tab and Escape. */
  onKeyDown?: KeyboardEventHandler;
  children: ReactNode;
}

const TABBABLE =
  'a[href], button, input, select, textarea, summary, [tabindex]:not([tabindex="-1"])';

function tabbable(dialog: HTMLElement) {
  return [...dialog.querySelectorAll<HTMLElement>(TABBABLE)].filter(
    (item) =>
      item.tabIndex >= 0 &&
      !(item as HTMLButtonElement).disabled &&
      !item.closest("[hidden], [inert]"),
  );
}

/** Where each open dialog was opened from, so that one which replaces another
 * can still return focus to the window. */
const openers = new WeakMap<Element, HTMLElement[]>();

/** The control last focused or clicked. Where a dialog came from can't be read
 * off the focus alone: WebKit doesn't focus a clicked button, and a button
 * that disables itself while its work runs drops the focus. */
let lastUsed: HTMLElement | null = null;
// Guarded: tests of a dialog's plain functions import this without a DOM.
if (typeof document !== "undefined") {
  const note = (event: Event) => {
    const control = (event.target as Element).closest?.<HTMLElement>(TABBABLE);
    if (control) lastUsed = control;
  };
  document.addEventListener("focusin", note, true);
  document.addEventListener("click", note, true);
}

/** Puts the keyboard on the first of `openers` that will take it, or else
 * somewhere sensible in the window. */
function giveBack(openers: HTMLElement[]) {
  // The current tab before any other button: a list of selectors would give
  // them in page order.
  const fallbacks = ['[role="tab"][aria-selected="true"]', "button"].flatMap(
    (selector) => [...document.querySelectorAll<HTMLElement>(selector)],
  );
  for (const item of [...openers, ...fallbacks]) {
    if (!item.isConnected || item.closest("[hidden], [inert]")) continue;
    if ((item as HTMLButtonElement).disabled) continue;
    item.focus();
    if (document.activeElement === item) return;
  }
}

export function Dialog({
  label,
  className = "",
  onClose,
  backdropCloses = true,
  onSubmit,
  onKeyDown,
  children,
}: Props) {
  const box = useRef<HTMLElement>(null);
  // Read while rendering, before an autoFocus inside moves it.
  const [from] = useState(() => {
    const active = lastUsed?.isConnected
      ? lastUsed
      : (document.activeElement as HTMLElement | null);
    if (!active || active === document.body) return [];
    const within = active.closest('[role="dialog"]');
    return [active, ...((within && openers.get(within)) || [])];
  });
  const close = useRef(onClose);
  useLayoutEffect(() => {
    close.current = onClose;
  });

  useEffect(() => {
    const dialog = box.current!;
    openers.set(dialog, from);
    // Escape is easy to press by accident, so it leaves a dialog open while
    // something inside says there's work or choices it would lose.
    const escape = () => {
      if (!dialog.querySelector("[data-hold-escape]")) close.current?.();
    };
    const layer: Layer = { modal: true, escape, element: () => dialog };
    const pop = pushLayer(layer);
    const enter = () => (tabbable(dialog)[0] ?? dialog).focus();
    if (!dialog.contains(document.activeElement)) dialog.focus();

    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Tab" || !isTopLayer(layer)) return;
      const items = tabbable(dialog);
      const active = document.activeElement;
      const edge = event.shiftKey ? items[0] : items.at(-1);
      // Only the ends are handled; the platform decides what else Tab visits.
      if (
        active === edge ||
        active === dialog ||
        !dialog.contains(active) ||
        !items.length
      ) {
        event.preventDefault();
        (
          (event.shiftKey ? items.at(-1) : items[0]) ?? (dialog as HTMLElement)
        ).focus();
      }
    };
    let pulling: number | undefined;
    const onFocus = () => {
      // Deferred: whatever is closing the dialog may move the focus first.
      window.clearTimeout(pulling);
      pulling = window.setTimeout(() => {
        // A dialog in a hidden tab is never on top.
        if (!isTopLayer(layer)) return;
        const active = document.activeElement;
        if (dialog.isConnected && active && !dialog.contains(active)) enter();
      });
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("focusin", onFocus);
    // A step or result that replaces the focused control would otherwise drop
    // the keyboard behind the dialog.
    const observer = new MutationObserver(() => {
      const active = document.activeElement;
      if (isTopLayer(layer) && (!active || active === document.body))
        dialog.focus();
    });
    observer.observe(dialog, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["disabled", "hidden"],
    });
    return () => {
      pop();
      observer.disconnect();
      window.clearTimeout(pulling);
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("focusin", onFocus);
      queueMicrotask(() => {
        if (dialog.isConnected) return;
        const active = document.activeElement;
        // Something else, such as the next dialog, already has the keyboard.
        if (active && active !== document.body && active.isConnected) return;
        giveBack(from);
      });
    };
  }, [from]);

  const semantics = {
    role: "dialog",
    "aria-modal": true,
    "aria-label": label,
    tabIndex: -1,
    ref: box as React.RefObject<HTMLDivElement>,
  };
  const classes = `modal ${className}`.trim();
  return (
    <div
      className="modal-backdrop"
      // A form can't take the dialog role, so there the backdrop does.
      {...(onSubmit ? semantics : {})}
      onKeyDown={onKeyDown}
      onClick={(event) => {
        if (backdropCloses && event.target === event.currentTarget) onClose?.();
      }}
    >
      {onSubmit ? (
        <form className={classes} onSubmit={onSubmit}>
          {children}
        </form>
      ) : (
        <div className={classes} {...semantics}>
          {children}
        </div>
      )}
    </div>
  );
}
