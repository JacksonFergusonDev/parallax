// The library window's own keyboard shortcuts. The menu bar has more, in
// useLibraryMenu.ts.
import { useEffect, useRef } from "react";
import { modalOpen } from "../a11y/layers";
import { isPrimaryMod } from "../platform";
import type { View } from "../preferences";

interface Shortcuts {
  focusSearch: () => void;
  searchInside: () => void;
  focusDetails: () => void;
  addFiles: () => void;
  show: (view: View) => void;
  selectAll: () => void;
  /** Escape, outside a field. */
  closeDetails: () => void;
}

const VIEWS: Record<string, View> = {
  "1": "library",
  "2": "device",
  "3": "reading",
};

/** Always runs the `shortcuts` of the latest render. */
export function useShortcuts(enabled: boolean, shortcuts: Shortcuts) {
  const latest = useRef(shortcuts);
  useEffect(() => {
    latest.current = shortcuts;
  });

  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      // A dialog has the keyboard to itself.
      if (modalOpen()) return;
      const run = latest.current;
      const mod = isPrimaryMod(e) && !e.shiftKey;
      const key = e.key.toLowerCase();
      // App-wide shortcuts work even while typing.
      if (isPrimaryMod(e) && e.shiftKey && key === "f") {
        e.preventDefault();
        run.searchInside();
        return;
      }
      if (mod && key === "f") {
        e.preventDefault();
        run.focusSearch();
        return;
      }
      if (mod && key === "i") {
        e.preventDefault();
        run.focusDetails();
        return;
      }
      if (mod && key === "o") {
        e.preventDefault();
        run.addFiles();
        return;
      }
      if (mod && key in VIEWS) {
        e.preventDefault();
        run.show(VIEWS[key]);
        return;
      }
      const typing = (e.target as HTMLElement).closest(
        "input, textarea, select",
      );
      if (typing) {
        if (e.key === "Escape") {
          // Out of the field, but not out of the panel it's in.
          const field = e.target as HTMLElement;
          const panel = field.closest<HTMLElement>(".panel-slot > *");
          if (panel) {
            panel.tabIndex = -1;
            panel.focus();
          } else field.blur();
        }
        return;
      }
      if (e.key === "Escape") run.closeDetails();
      if (mod && key === "a") {
        e.preventDefault();
        run.selectAll();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [enabled]);
}
