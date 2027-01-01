// Sending library books to the connected device, updating the copies there and
// putting them in collections.
import { useState } from "react";
import type { BookId, DeviceInfo } from "../api/bindings";
import { changeCollections } from "../api/collections";
import type { Book } from "../api/library";
import { getSetting } from "../api/settings";
import { sendBooks } from "../api/transfers";
import { brand } from "../device";
import { skippedPagesNote } from "../library";
import { confirmComicTransfer, confirmOriginalComics } from "./confirmTransfer";
import type { Notify } from "./notice";
import type { DeviceChanges } from "./deviceChanges";
import type { DeviceContents } from "./useDeviceContents";
import { unfiled, type Transfers } from "./useTransferProgress";
import type { SetWork, Work } from "./work";

/** Chosen in place of a collection, to name a new one. */
export const NEW_COLLECTION = "\u0000new";

export function useSending({
  device,
  writable,
  books,
  alreadyThere,
  contents,
  changes,
  transfers,
  working,
  setWorking,
  notify,
}: {
  device: DeviceInfo | null;
  /** The connected device, if books can be sent to it. */
  writable: DeviceInfo | null;
  books: Book[];
  /** The selected books with a copy on the device. */
  alreadyThere: Book[];
  contents: DeviceContents;
  changes: DeviceChanges;
  transfers: Transfers;
  working: Work | null;
  setWorking: SetWork;
  notify: Notify;
}) {
  const { onDevice, refreshCopies, refreshCollections, touch } = contents;
  /** Collection to put sent books in: "" none, NEW_COLLECTION, or a name. */
  const [into, setInto] = useState("");
  const [newCollection, setNewCollection] = useState("");

  const transfer = async (kind: "sending" | "updating", ids: BookId[]) => {
    if (!device || ids.length === 0) return;
    let thenEject = false;
    setWorking(kind);
    notify(null);
    try {
      if (
        kind === "updating" &&
        !(await confirmOriginalComics(books, onDevice, ids))
      )
        return;
      if (
        !(await confirmComicTransfer(
          books,
          device,
          kind === "updating"
            ? ids.filter((id) => !onDevice.get(id)?.original_comic)
            : ids,
          kind === "updating",
        ))
      )
        return;
      const collection = !device.capabilities.native_collections
        ? null
        : into === NEW_COLLECTION
          ? newCollection.trim() || null
          : into || null;
      const { outcomes, filing_error } = await transfers.run(
        ids,
        async (report) =>
          kind === "sending"
            ? sendBooks(device.mount, ids, collection, report)
            : unfiled(await changes.update(device, ids, report)),
      );
      let filingError = filing_error;
      if (kind === "sending" && collection && alreadyThere.length > 0) {
        // Selected books that were already on the Kobo join the collection too.
        await changeCollections(device.mount, [
          {
            kind: "add",
            name: collection,
            content_ids: alreadyThere.map(
              (b) => onDevice.get(b.id)!.content_id,
            ),
          },
        ]).catch((e) => (filingError ??= String(e)));
      }
      if (kind === "sending" && collection && !filingError) {
        await refreshCollections(device);
        setInto(collection);
        setNewCollection("");
      }
      const failed = outcomes.filter((o) => "Err" in o.result).length;
      thenEject =
        kind === "sending" &&
        failed === 0 &&
        !filingError &&
        (await getSetting("eject_after_send").catch(() => null)) === "on";
      notify(
        failed || filingError
          ? {
              kind: "error",
              text: [
                failed
                  ? `${failed} of ${outcomes.length} failed. Hover a book to see why.`
                  : "Sent.",
                skippedPagesNote(outcomes),
                filingError &&
                  `The books on your ${brand(device)} couldn't be added to collections: ${filingError}`,
              ]
                .filter(Boolean)
                .join(" "),
            }
          : {
              kind: "info",
              text: [
                kind === "sending"
                  ? `Sent. Eject your ${brand(device)} and unplug it to see the new books.`
                  : `Updated. Eject your ${brand(device)} to see the changes.`,
                skippedPagesNote(outcomes),
              ]
                .filter(Boolean)
                .join(" "),
            },
      );
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    } finally {
      await refreshCopies(device);
      // Even a partially failed transfer may have changed device metadata.
      touch();
      if (device.capabilities.native_collections)
        void refreshCollections(device);
      setWorking(null);
    }
    if (thenEject) await changes.eject();
  };

  /** Puts selected books that are already on the Kobo into a collection. */
  const addToCollection = async (name: string) => {
    if (!device) return;
    const n = alreadyThere.length;
    try {
      await changeCollections(device.mount, [
        {
          kind: "add",
          name,
          content_ids: alreadyThere.map((b) => onDevice.get(b.id)!.content_id),
        },
      ]);
      notify({
        kind: "info",
        text: `Added ${n} ${n === 1 ? "book" : "books"} to “${name}”. Eject your Kobo to see it.`,
      });
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    }
    touch();
    await refreshCollections(device);
  };

  /** Sends books from the review, showing progress on them as usual. */
  const sendReviewed = async (ids: BookId[]) => {
    if (!writable) return unfiled([]);
    // Books added during a send can be reviewed while it's still running. A
    // string, like the errors commands give.
    if (working)
      throw "Parallax is still working on your other books. Try again once it's done.";
    setWorking("sending");
    try {
      if (!(await confirmComicTransfer(books, writable, ids))) return null;
      return await transfers.run(ids, (report) =>
        sendBooks(writable.mount, ids, null, report),
      );
    } finally {
      await refreshCopies(writable);
      if (contents.isConnected(writable)) touch();
      setWorking(null);
    }
  };

  return {
    into,
    setInto,
    newCollection,
    setNewCollection,
    send: (ids: BookId[]) => transfer("sending", ids),
    update: (ids: BookId[]) => transfer("updating", ids),
    addToCollection,
    sendReviewed,
  };
}

export type Sending = ReturnType<typeof useSending>;
