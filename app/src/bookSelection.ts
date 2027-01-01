// Which books are selected in a list or grid, for the library and a device's
// books alike. What a click or key selects is in selection.ts.
import { useCallback, useRef, useState } from "react";
import { clickSelect, type Modifiers } from "./selection";

/** `order` is every selectable id as shown, which a range runs along. */
export function useBookSelection<Id>(order: readonly Id[]) {
  const [selected, setSelected] = useState<Set<Id>>(new Set());
  const anchor = useRef<Id | null>(null);
  const rangeBase = useRef<ReadonlySet<Id> | null>(null);

  /** Starts the next range afresh. */
  const clearAnchor = useCallback(() => {
    anchor.current = null;
    rangeBase.current = null;
  }, []);

  const onSelect = useCallback(
    (id: Id, e: Modifiers) =>
      setSelected((prev) => clickSelect(prev, id, order, anchor, e, rangeBase)),
    [order],
  );

  /** Shift with an arrow, Home or End moved focus between two books. */
  const onShiftSelect = useCallback(
    (from: { id: Id }, to: { id: Id }) => {
      if (anchor.current === null) {
        anchor.current = from.id;
        rangeBase.current = null;
      }
      setSelected((prev) =>
        clickSelect(
          prev,
          to.id,
          order,
          anchor,
          { shiftKey: true, metaKey: false, ctrlKey: false },
          rangeBase,
        ),
      );
    },
    [order],
  );

  return { selected, setSelected, clearAnchor, onSelect, onShiftSelect };
}
