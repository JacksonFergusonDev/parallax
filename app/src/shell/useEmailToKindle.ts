// Emailing the selected books with Amazon's Send to Kindle.
import type { BookId } from "../api/bindings";
import { useEffect, useState } from "react";
import { kindleEmailSettings } from "../api/settings";
import { emailToKindle } from "../api/transfers";
import type { Notify } from "./notice";
import { unfiled, type Transfers } from "./useTransferProgress";
import type { SetWork } from "./work";

export function useEmailToKindle({
  selected,
  busy,
  transfers,
  setWorking,
  notify,
}: {
  selected: ReadonlySet<BookId>;
  busy: boolean;
  transfers: Transfers;
  setWorking: SetWork;
  notify: Notify;
}) {
  /** The Kindle address books are emailed to, once set in Settings. */
  const [to, setTo] = useState("");
  const hasSelection = selected.size > 0;
  useEffect(() => {
    // Read again when a selection starts, as Settings may have changed it.
    if (!hasSelection) return;
    let alive = true;
    kindleEmailSettings()
      .then((s) => alive && setTo(s.to.trim()))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [hasSelection]);

  const send = async () => {
    const ids = [...selected];
    if (!ids.length || busy) return;
    setWorking("emailing");
    notify(null);
    try {
      const { outcomes } = await transfers.run(ids, async (report) =>
        unfiled(await emailToKindle(ids, report)),
      );
      const sent = outcomes.filter((o) => "Ok" in o.result).length;
      const failed = outcomes.length - sent;
      notify(
        failed
          ? {
              kind: "error",
              text: `${failed} of ${outcomes.length} weren't emailed. Hover a book to see why.`,
            }
          : {
              kind: "info",
              text: `Emailed ${sent} ${sent === 1 ? "book" : "books"} to ${to}. Amazon delivers them to your Kindle in a few minutes.`,
            },
      );
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    } finally {
      setWorking(null);
    }
  };

  return { to, send };
}
