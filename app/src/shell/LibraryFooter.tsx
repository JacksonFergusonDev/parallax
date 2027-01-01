// The library's footer: what just happened, and what can be done with the
// selected books.
import type { ReactNode } from "react";
import { Eject, Mail, Plus, RefreshCw, Send, Trash2 } from "lucide-react";
import type { Collection, DeviceInfo } from "../api/bindings";
import type { BookOperation } from "../bookProgress";
import { BatchTransferBar } from "../components/BatchTransferBar";
import { BookProgressBar } from "../components/BookProgressBar";
import { CollectionMenu } from "../components/CollectionMenu";
import { brand } from "../device";
import { flaggedCount, plural, type ReviewBatch } from "../importReview";
import { selectionHint } from "../selection";
import type { BatchTransferProgress } from "../transferEstimate";
import type { LibraryActions } from "./useLibraryMenu";
import type { Notice } from "./notice";
import { NEW_COLLECTION, type Sending } from "./useSending";
import type { Busy } from "./work";

interface Props {
  device: DeviceInfo | null;
  /** How many books are selected, and how many of them can be sent, are out of
   * date on the device, or are on it at all. */
  selected: number;
  toSend: number;
  toUpdate: number;
  alreadyThere: number;
  /** Ejecting would show something new on the device. */
  ejectShowsChanges: boolean;
  collections: Collection[];
  sending: Sending;
  onNewCollection: () => void;
  email: { to: string; send: () => void };
  actions: LibraryActions;
  busy: Busy | null;
  importing: boolean;
  batch: BatchTransferProgress | null;
  /** A review is open, and shows the transfer itself. */
  reviewing: boolean;
  /** What just happened. */
  children: ReactNode;
}

export function LibraryFooter({
  device,
  selected,
  toSend,
  toUpdate,
  alreadyThere,
  ejectShowsChanges,
  collections,
  sending,
  onNewCollection,
  email,
  actions,
  busy,
  importing,
  batch,
  reviewing,
  children,
}: Props) {
  const name = brand(device);
  const writable = device?.read_only === null && !device.unavailable;
  return (
    <footer className="actions">
      {batch && !reviewing && <BatchTransferBar progress={batch} />}
      <button
        className="secondary"
        onClick={actions.addFiles}
        disabled={busy !== null}
      >
        <Plus />
        {importing ? "Adding…" : "Add books…"}
      </button>
      {children}
      <span className="spacer" />
      {selected > 0 && (
        <button
          className="secondary danger"
          onClick={actions.remove}
          disabled={busy !== null}
        >
          <Trash2 />
          Remove
        </button>
      )}
      {email.to && selected > 0 && (
        <button
          className="secondary"
          onClick={email.send}
          disabled={busy !== null}
          title={`Email the selected books to ${email.to} with Send to Kindle`}
        >
          <Mail />
          {busy === "emailing" ? "Emailing…" : "Email to Kindle"}
        </button>
      )}
      {device && ejectShowsChanges && (
        <button
          className="secondary"
          onClick={actions.eject}
          disabled={busy !== null}
        >
          <Eject />
          {busy === "ejecting" ? "Ejecting…" : `Eject ${name}`}
        </button>
      )}
      {toUpdate > 0 && (
        <button
          className="secondary"
          onClick={actions.update}
          disabled={!device || busy !== null}
          title={`Send your edits to the copies on your ${name}, keeping reading progress`}
        >
          <RefreshCw />
          {busy === "updating" ? "Updating…" : `Update ${toUpdate} on ${name}`}
        </button>
      )}
      {device?.capabilities.native_collections && toSend > 0 && (
        <CollectionPicker
          sending={sending}
          collections={collections}
          disabled={busy !== null}
        />
      )}
      {device?.capabilities.native_collections &&
        device.read_only === null &&
        toSend === 0 &&
        alreadyThere > 0 && (
          <CollectionMenu
            label={`Add ${alreadyThere} to collection`}
            collections={collections}
            disabled={busy !== null}
            onPick={sending.addToCollection}
            onNew={onNewCollection}
          />
        )}
      <button
        className="primary"
        onClick={actions.send}
        disabled={!writable || toSend === 0 || busy !== null}
        title={
          !device
            ? "Connect your Kobo or Kindle to send books"
            : (device.unavailable ?? device.read_only ?? undefined)
        }
      >
        <Send />
        {busy === "sending"
          ? "Sending…"
          : toSend > 0
            ? `Send ${toSend} to ${name}`
            : `Send to ${name}`}
      </button>
    </footer>
  );
}

/** Where sent books go on the device. */
function CollectionPicker({
  sending,
  collections,
  disabled,
}: {
  sending: Sending;
  collections: Collection[];
  disabled: boolean;
}) {
  return (
    <>
      <select
        className="collection-select"
        aria-label="Collection for sent books"
        value={sending.into}
        onChange={(e) => sending.setInto(e.target.value)}
        disabled={disabled}
      >
        <option value="">No collection</option>
        {collections.map((c) => (
          <option key={c.name} value={c.name}>
            Into “{c.name}”
          </option>
        ))}
        <option value={NEW_COLLECTION}>New collection…</option>
      </select>
      {sending.into === NEW_COLLECTION && (
        <input
          className="new-collection"
          aria-label="Collection name"
          placeholder="Collection name"
          value={sending.newCollection}
          onChange={(e) => sending.setNewCollection(e.target.value)}
          autoFocus
        />
      )}
    </>
  );
}

/** The one thing worth saying: progress, then books to look over, then the
 * last notice, then how to select. */
export function LibraryStatus({
  operation,
  offer,
  onAccept,
  onDecline,
  notice,
}: {
  operation: BookOperation | null;
  /** Books just added, offered for review. */
  offer: ReviewBatch | null;
  onAccept: () => void;
  onDecline: () => void;
  notice: Notice | null;
}) {
  return operation ? (
    <BookProgressBar operation={operation} />
  ) : offer ? (
    <span className="notice notice-info review-offer">
      {plural(offer.ids.length, "book")} added · {flaggedCount(offer)} could use
      attention
      <button className="link" onClick={onAccept}>
        Review
      </button>
      <button className="link" onClick={onDecline}>
        Not now
      </button>
    </span>
  ) : notice ? (
    <span className={`notice notice-${notice.kind}`} title={notice.text}>
      {notice.text}
    </span>
  ) : (
    <span className="notice notice-info">{selectionHint()}</span>
  );
}
