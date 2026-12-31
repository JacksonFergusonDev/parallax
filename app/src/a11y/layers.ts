// The open dialogs and menus, newest last. Escape reaches only the newest, and
// nothing behind it, so one press closes one thing.

export interface Layer {
  /** Closes the layer; null while it can't be closed. */
  escape: (() => void) | null;
  /** A modal dialog: the window's own shortcuts are off while it's open. */
  modal?: boolean;
  /** Where it is, so that one in a hidden tab doesn't count. */
  element?: () => Element | null;
}

const layers: Layer[] = [];

/** Whether something is out of sight, in a tab that isn't showing. */
export const inHiddenTab = (element: Element | null | undefined) =>
  !!element?.closest("[hidden]");

const showing = () => layers.filter((layer) => !inHiddenTab(layer.element?.()));

function onKey(event: KeyboardEvent) {
  const top = showing().at(-1);
  if (!top || event.key !== "Escape") return;
  // An input method uses Escape to drop what it's composing. WebKit says so
  // with the key code alone.
  if (event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  event.stopPropagation();
  top.escape?.();
}

export function pushLayer(layer: Layer): () => void {
  // Added again on each push; the browser keeps only one.
  window.addEventListener("keydown", onKey, true);
  layers.push(layer);
  return () => {
    const index = layers.indexOf(layer);
    if (index >= 0) layers.splice(index, 1);
  };
}

export const isTopLayer = (layer: Layer) => showing().at(-1) === layer;

export const modalOpen = () => showing().some((layer) => layer.modal);
