// The open dialogs and menus, newest last. Escape reaches only the newest, and
// nothing behind it, so one press closes one thing.

export interface Layer {
  /** Closes the layer; null while it can't be closed. */
  escape: (() => void) | null;
  /** A modal dialog: the window's own shortcuts are off while it's open. */
  modal?: boolean;
}

const layers: Layer[] = [];

function onKey(event: KeyboardEvent) {
  const top = layers.at(-1);
  if (!top || event.key !== "Escape" || event.isComposing) return;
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

export const isTopLayer = (layer: Layer) => layers.at(-1) === layer;

export const modalOpen = () => layers.some((layer) => layer.modal);
