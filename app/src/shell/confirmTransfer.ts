// What you're asked before comics go to a device.
import { ask } from "@tauri-apps/plugin-dialog";
import type { BookId, DeviceInfo, OnDevice } from "../api/bindings";
import type { Book } from "../api/library";
import { comicTransferEstimate } from "../api/transfers";
import { formatSize } from "../duplicates";

/** Says how much space prepared comics will take, if `ids` has any. */
export async function confirmComicTransfer(
  books: Book[],
  target: DeviceInfo,
  ids: BookId[],
  updating = false,
) {
  const comics = books.filter(
    (book) => book.format === "cbz" && ids.includes(book.id),
  );
  if (comics.length === 0) return true;
  const estimate = await comicTransferEstimate(target.mount, ids);
  if (!estimate) return true;
  const screen =
    estimate.source === "assumed"
      ? " The screen size is assumed."
      : estimate.source === "covers"
        ? " The screen size was estimated from Kobo covers."
        : "";
  const storage =
    estimate.bytes > estimate.free
      ? " The transfer may exceed the available space."
      : "";
  const series =
    !updating && comics.some((book) => book.series)
      ? " Reconnect after the Kobo imports the comics to apply series."
      : "";
  return ask(
    `Prepare comics for ${estimate.width} × ${estimate.height}.${screen}

Estimated transfer: ${formatSize(estimate.bytes)}. Available: ${formatSize(estimate.free)}.${storage}

Notes and bookmarks are unavailable on the Kobo for sideloaded fixed-layout books.${series}`,
    {
      title: updating ? "Update comics on Kobo?" : "Send comics to Kobo?",
      okLabel: updating ? "Update" : "Send",
      cancelLabel: "Cancel",
    },
  );
}

/** Comics on the Kobo as their original CBZ only take edited details.
 * Says what updating them will and won't do before it happens. */
export function confirmOriginalComics(
  books: Book[],
  onDevice: ReadonlyMap<BookId, OnDevice>,
  ids: BookId[],
) {
  const originals = books.filter(
    (b) => ids.includes(b.id) && onDevice.get(b.id)?.original_comic,
  );
  if (originals.length === 0) return Promise.resolve(true);
  const one = originals.length === 1;
  const [it, its, files] = one
    ? ["it", "its", "file"]
    : ["them", "their", "files"];
  const which = one
    ? `“${originals[0].title}” is`
    : `${originals.length} comics are`;
  return ask(
    `${which} on your Kobo as the original CBZ ${files}, so Parallax updates ${its} title, author and series there. You keep your place.

The pages and cover on your Kobo stay as they are, so comic page settings and cover changes won't show. To get a copy prepared for your Kobo's screen instead, remove ${it} from your Kobo and send ${it} again. You'll start from the beginning.`,
    {
      title: "Update comic details?",
      okLabel: "Update Details",
      cancelLabel: "Cancel",
    },
  );
}
