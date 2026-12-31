// Click and keyboard selection shared by every list and grid of books: a click
// selects just that item (or clears it if it was the only one), Cmd/Ctrl-click
// adds or removes one, and Shift-click / Shift+Arrow extends or shrinks a
// range from the anchor relative to the selection before the range began.

export { selectionHint } from "./platform";

export interface Modifiers {
  shiftKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
}

/** The selection after clicking `id`; `anchor` is the last item clicked and is
 * updated. When `rangeBase` is provided, reversing a Shift range shrinks back
 * cleanly relative to the selection before the Shift gesture started. */
export function clickSelect<T>(
  prev: ReadonlySet<T>,
  id: T,
  order: readonly T[],
  anchor: { current: T | null },
  e: Modifiers,
  rangeBase?: { current: ReadonlySet<T> | null },
): Set<T> {
  if (e.shiftKey && anchor.current !== null) {
    const [a, b] = [order.indexOf(anchor.current), order.indexOf(id)].sort(
      (x, y) => x - y,
    );
    if (a >= 0) {
      const base = rangeBase ? (rangeBase.current ?? prev) : prev;
      if (rangeBase && rangeBase.current === null) rangeBase.current = prev;
      return new Set([...base, ...order.slice(a, b + 1)]);
    }
  }
  anchor.current = id;
  if (rangeBase) rangeBase.current = null;
  if (e.metaKey || e.ctrlKey) {
    const next = new Set(prev);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    return next;
  }
  return prev.size === 1 && prev.has(id) ? new Set() : new Set([id]);
}

/** The selected item, if there's just the one. */
export const only = <T>(selected: ReadonlySet<T>): T | null =>
  selected.size === 1 ? [...selected][0] : null;
