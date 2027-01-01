// Updates to Parallax.
import type { UpdateInfo, UpdateProgress } from "./bindings";
import { call, on } from "./ipc";

/** The update a check already found, if the window missed its event. */
export const updateAvailable = () => call("update_available");
/** Installs the update, downloading it first unless it's ready, then
 * restarts Parallax. */
export const installUpdate = () => call("update_install");
export const skipUpdate = (version: string) => call("update_skip", { version });
export const onUpdateAvailable = (handler: (update: UpdateInfo) => void) =>
  on("update-available", handler);
export const onUpdateProgress = (handler: (progress: UpdateProgress) => void) =>
  on("update-progress", handler);
