// The one place a window calls the app or listens to it. The names, arguments,
// answers and payloads come from bindings.ts, which is made from the Rust.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type Options, type UnlistenFn } from "@tauri-apps/api/event";
import type { BookProgress, Commands, Events } from "./bindings";

export type Command = keyof Commands;
export type Args<C extends Command> = Commands[C]["args"];
export type Answer<C extends Command> = Commands[C]["result"];

/** The commands that take no arguments. */
type Bare = {
  [C in Command]: Args<C> extends Record<string, never> ? C : never;
}[Command];

/** Runs one of the app's commands. Rejects with its message when it fails. */
export function call<C extends Bare>(command: C): Promise<Answer<C>>;
export function call<C extends Command>(
  command: C,
  args: Args<C>,
): Promise<Answer<C>>;
export function call(command: Command, ...args: [Args<Command>?]) {
  return invoke(command, ...args);
}

/** Calls `handler` with what each `event` carries, until the promised function
 * is called. */
export const on = <E extends keyof Events>(
  event: E,
  handler: (payload: Events[E]) => void,
  options?: Options,
): Promise<UnlistenFn> =>
  listen<Events[E]>(event, (e) => handler(e.payload), options);

export type ReportBookProgress = (progress: BookProgress) => void;

/** Only the command that owns the channel can report to this caller. */
export function progressArgs<T>(report?: (event: T) => void) {
  return report ? { progress: new Channel(report) } : {};
}
