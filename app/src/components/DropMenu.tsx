// A button that opens a menu: arrows, Home and End move through it, Escape and
// Tab close it, and choosing returns focus to the button first, so whatever
// opens next can return it there too.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { pushLayer } from "../a11y/layers";

interface Props {
  /** The button's contents. */
  trigger: ReactNode;
  disabled?: boolean;
  /** Menu items: buttons with role="menuitem" and tabIndex -1, each calling
   * `pick` with what it does. */
  children: (pick: (run: () => void) => () => void) => ReactNode;
}

export function DropMenu({ trigger, disabled, children }: Props) {
  const [open, setOpen] = useState<"first" | "last" | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);

  const items = () => [
    ...(menu.current?.querySelectorAll<HTMLButtonElement>(
      '[role="menuitem"]:not(:disabled)',
    ) ?? []),
  ];
  const dismiss = () => {
    setOpen(null);
    button.current?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const all = items();
    (open === "first" ? all[0] : all.at(-1))?.focus();
    const outside = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(null);
    };
    window.addEventListener("mousedown", outside);
    const pop = pushLayer({ escape: dismiss, element: () => root.current });
    return () => {
      pop();
      window.removeEventListener("mousedown", outside);
    };
  }, [open]);

  const onMenuKey = (e: React.KeyboardEvent) => {
    if (e.key === "Tab") {
      // Tab leaves from the button, not from an item about to go away.
      dismiss();
      return;
    }
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const next =
      e.key === "ArrowDown"
        ? all[(at + 1) % all.length]
        : e.key === "ArrowUp"
          ? all[(at <= 0 ? all.length : at) - 1]
          : e.key === "Home"
            ? all[0]
            : e.key === "End"
              ? all.at(-1)
              : null;
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    next?.focus();
  };

  return (
    <div className="menu-root" ref={root}>
      <button
        ref={button}
        className="secondary"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open !== null}
        onClick={() => setOpen((o) => (o ? null : "first"))}
        onKeyDown={(e) => {
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          e.stopPropagation();
          setOpen(e.key === "ArrowDown" ? "first" : "last");
        }}
      >
        {trigger}
      </button>
      {open && (
        <div className="menu" role="menu" ref={menu} onKeyDown={onMenuKey}>
          {children((run) => () => {
            dismiss();
            run();
          })}
        </div>
      )}
    </div>
  );
}
