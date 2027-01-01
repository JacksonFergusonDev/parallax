// Reading stats, status and layout.
import type { ContentId, DeviceAddress, ReadStatus } from "./bindings";
import { deviceTag, peek, put, read, write } from "./cached";
import { goodreadsInsights } from "./goodreads";
import { highlightsList } from "./highlights";
import { call } from "./ipc";

/** Asks for the stats saved last, from no device. */
const SAVED = { mount: null };

/** The reading stats last saved from a Kobo, cached like other reads. */
export const savedReadingStats = () =>
  read("reading_stats", SAVED, ["reading-stats"]);
/** Saved stats already loaded, or undefined when they aren't yet. */
export const peekSavedReadingStats = () => peek("reading_stats", SAVED);
/** Reads fresh stats from the Kobo at `mount`, which saves them, and makes
 * them the cached saved stats. Reads the device over USB, so call it when
 * someone looks at the stats rather than ahead of time. */
export async function refreshReadingStats(mount: DeviceAddress) {
  const stats = await call("reading_stats", { mount });
  put("reading_stats", SAVED, stats, ["reading-stats"]);
  return stats;
}
export const setReadingStatus = (
  mount: DeviceAddress,
  contentIds: ContentId[],
  status: ReadStatus,
  resetPosition: boolean,
  resetTime: boolean,
) =>
  write(
    "set_reading_status",
    { mount, contentIds, status, resetPosition, resetTime },
    [deviceTag(mount), "library"],
  );
/** Sets the reading layout from Settings › Kobo on these books. */
export const setReadingLayout = (
  mount: DeviceAddress,
  contentIds: ContentId[],
) => write("set_reading_layout", { mount, contentIds }, [deviceTag(mount)]);

/** Loads what Reading shows from the library in the background, so its
 * first opening draws at once. Only reads the library, never a device. */
export function prefetchReading() {
  void savedReadingStats().catch(() => undefined);
  void goodreadsInsights().catch(() => undefined);
  void highlightsList().catch(() => undefined);
}
