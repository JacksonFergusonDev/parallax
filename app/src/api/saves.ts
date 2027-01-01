// The order settings are saved and read in, within this window.

let lastSave: Promise<unknown> = Promise.resolve();
/** Commands run side by side, so saves that could overwrite each other go one
 * at a time: the last thing you chose is what's kept. */
export function inTurn<T>(save: () => Promise<T>): Promise<T> {
  const saved = lastSave.then(save);
  lastSave = saved.catch(() => undefined);
  return saved;
}
/** Reads what this window has saved so far, not what was there before. */
export const onceSaved = <T>(ask: () => Promise<T>): Promise<T> =>
  lastSave.then(ask);
