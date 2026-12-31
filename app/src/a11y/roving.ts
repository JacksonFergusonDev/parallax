// Arrow keys for groups that take one Tab stop: radio groups and tab lists
// built from buttons. Works on the DOM, so React (`ref={radioGroup}`) and the
// reader's plain markup share it.

interface Pattern {
  items: string;
  selected: string;
  keys: Record<string, 1 | -1 | "first" | "last">;
}

const RADIOS: Pattern = {
  items: '[role="radio"]',
  selected: "aria-checked",
  keys: {
    ArrowRight: 1,
    ArrowDown: 1,
    ArrowLeft: -1,
    ArrowUp: -1,
    Home: "first",
    End: "last",
  },
};

const TABS: Pattern = {
  items: '[role="tab"]',
  selected: "aria-selected",
  keys: { ArrowRight: 1, ArrowLeft: -1, Home: "first", End: "last" },
};

function follow(group: HTMLElement | null, pattern: Pattern) {
  if (!group) return;
  const items = () =>
    [...group.querySelectorAll<HTMLElement>(pattern.items)].filter(
      (item) => !item.hidden && !(item as HTMLButtonElement).disabled,
    );
  // The chosen item is the Tab stop, or the first when none is.
  const sync = () => {
    const all = items();
    const stop =
      all.find((item) => item.getAttribute(pattern.selected) === "true") ??
      all[0];
    for (const item of all) item.tabIndex = item === stop ? 0 : -1;
  };
  const onKey = (event: KeyboardEvent) => {
    const step = pattern.keys[event.key];
    if (step === undefined) return;
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const all = items();
    const at = all.indexOf(event.target as HTMLElement);
    if (at < 0) return;
    // Arrows move within the group only: not the page, the book or a shortcut.
    event.preventDefault();
    event.stopPropagation();
    const next =
      step === "first"
        ? 0
        : step === "last"
          ? all.length - 1
          : (at + step + all.length) % all.length;
    all[next].focus();
    all[next].click();
  };
  const observer = new MutationObserver(sync);
  observer.observe(group, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: [pattern.selected, "disabled", "hidden"],
  });
  group.addEventListener("keydown", onKey);
  sync();
  return () => {
    observer.disconnect();
    group.removeEventListener("keydown", onKey);
  };
}

export const radioGroup = (group: HTMLElement | null) => follow(group, RADIOS);
export const tabList = (list: HTMLElement | null) => follow(list, TABS);
