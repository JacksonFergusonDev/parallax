// Reads the main window keeps for a while, and the changes that make it read
// them again. Each read names the tags it depends on; each write names the
// tags it changes.
import type { BookId, DeviceAddress } from "./bindings";
import { call, type Answer, type Args, type Command } from "./ipc";
import { readCache } from "../readCache";

export const deviceTag = (mount: DeviceAddress) => `device:${mount}`;
export const coverSearchTag = (id: BookId) => `cover-search:${id}`;

export const read = <C extends Command>(
  command: C,
  args: Args<C>,
  tags: string[],
  maxAge?: number,
): Promise<Answer<C>> =>
  readCache.get([command, args], () => call(command, args), tags, maxAge);

/** For commands that run off the main thread, whose replies can overtake a
 * later change's: never answers with what was asked for before one. */
export const readCurrent = <C extends Command>(
  command: C,
  args: Args<C>,
  tags: string[],
): Promise<Answer<C>> =>
  readCache.getCurrent([command, args], () => call(command, args), tags);

/** What a finished read got, or undefined when there's none to use, so a view
 * can draw it on its first render. */
export const peek = <C extends Command>(command: C, args: Args<C>) =>
  readCache.peek<Answer<C>>([command, args]);

/** Keeps an answer that came some other way, as `read` would. */
export const put = <C extends Command>(
  command: C,
  args: Args<C>,
  answer: Answer<C>,
  tags: string[],
) => readCache.put([command, args], answer, tags);

export async function write<C extends Command>(
  command: C,
  args: Args<C>,
  tags: string[],
): Promise<Answer<C>> {
  try {
    return await call(command, args);
  } finally {
    // Failed batches can still have made partial changes. Invalidation also
    // removes pending reads, so an older response cannot refill the cache.
    readCache.invalidate(...tags);
  }
}
