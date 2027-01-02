// Looking up book details.
import type {
  Accepted,
  BookId,
  DeviceAddress,
  ImportProgress,
} from "./bindings";
import { write } from "./cached";
import { call, on } from "./ipc";

/** Looks up book metadata; `mount` adds a connected Kobo's clues. */
export const enhancePropose = (
  ids: BookId[],
  mount: DeviceAddress | null,
  metronIssue?: number,
) => call("enhance_propose", { ids, mount, metronIssue });
export const enhanceApply = (accepted: Accepted[]) =>
  write("enhance_apply", { accepted }, ["library", "plans"]);
export const openMetadataSource = (url: string) =>
  call("open_metadata_source", { url });
export const onEnhanceProgress = (handler: (p: ImportProgress) => void) =>
  on("enhance-progress", handler);
