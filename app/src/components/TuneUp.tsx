import { useEffect, useRef, useState } from "react";
import type { BookId, DeviceAddress, Proposal, Review } from "../api/bindings";
import { reviewBooks } from "../api/imports";
import { enhancePropose, onEnhanceProgress } from "../api/metadata";
import { tuneUpSave, tuneUpStart } from "../api/upkeep";
import { plural } from "../importReview";
import { batches, fixedLines, splitSure, type Fixed } from "../tuneUp";
import { ToolArt } from "./ToolArt";
import { Dialog } from "./Dialog";
import { useAnnounce } from "../a11y/announce";

/** What's left to decide once the sure fixes are saved. */
export interface TunedUp {
  review: Review;
  /** Lines saying what was fixed. */
  fixed: string[];
  /** Matches that aren't sure. */
  proposals: Proposal[];
  problems: string[];
}

interface Props {
  /** The whole library. */
  ids: BookId[];
  /** A connected Kobo whose series and folders are used as clues. */
  mount: DeviceAddress | null;
  /** Something was saved; the library should be reloaded. */
  onChanged: () => Promise<void>;
  onDone: (result: TunedUp) => void;
  onClose: () => void;
}

type Phase =
  | { kind: "start" }
  | { kind: "repairing" }
  | { kind: "looking"; done: number; title: string }
  | { kind: "checking" }
  | { kind: "failed"; message: string };

/**
 * Makes every fix that needs no decision, then hands over the rest. What's
 * found is saved a batch at a time, so it can be closed part way through.
 */
export function TuneUp({ ids, mount, onChanged, onDone, onClose }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "start" });
  // The library as it was when this opened: saving refreshes it.
  const [books] = useState(ids);
  const alive = useRef(true);
  const working = phase.kind !== "start" && phase.kind !== "failed";
  // Each stage once, not each book.
  useAnnounce(
    phase.kind === "repairing"
      ? "Repairing books and tidying genres…"
      : phase.kind === "looking"
        ? "Looking up your books…"
        : phase.kind === "checking"
          ? "Checking what's left…"
          : null,
  );

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const run = async () => {
    setPhase({ kind: "repairing" });
    let offset = 0;
    const unlisten = onEnhanceProgress((p) => {
      if (alive.current)
        setPhase({ kind: "looking", done: offset + p.index, title: p.title });
    });
    try {
      const started = await tuneUpStart();
      const fixed: Fixed = { ...started, detailed: 0 };
      let snapshotted = started.repaired + started.retagged > 0;
      if (snapshotted) await onChanged();

      const unsure: Proposal[] = [];
      const problems = new Set<string>();
      for (const batch of batches(books)) {
        if (!alive.current) return;
        setPhase({ kind: "looking", done: offset, title: "" });
        let found: Proposal[];
        try {
          found = await enhancePropose(batch, mount);
        } catch (e) {
          // Offline, or the Kobo was unplugged: the rest can still be done.
          problems.add(String(e));
          break;
        }
        // Closed while looking up: nothing more is saved.
        if (!alive.current) return;
        for (const problem of found.flatMap((p) => p.problems))
          problems.add(problem);
        const split = splitSure(found);
        unsure.push(...split.unsure);
        if (split.accepted.length) {
          fixed.detailed += (
            await tuneUpSave(split.accepted, !snapshotted)
          ).length;
          snapshotted = true;
          await onChanged();
        }
        offset += batch.length;
      }
      if (!alive.current) return;
      setPhase({ kind: "checking" });
      const review = await reviewBooks(books);
      if (!alive.current) return;
      onDone({
        review,
        fixed: fixedLines(fixed),
        proposals: unsure,
        problems: [...problems],
      });
    } catch (e) {
      if (alive.current) setPhase({ kind: "failed", message: String(e) });
    } finally {
      unlisten.then((stop) => stop());
    }
  };

  return (
    <Dialog
      label="Tune up library"
      className="tune-up"
      onClose={onClose}
      backdropCloses={false}
    >
      <div className="modal-head">
        <h2>Tune up library</h2>
        <button className="icon" aria-label="Close" onClick={onClose}>
          ×
        </button>
      </div>
      <ToolArt of="tune-up" />
      {phase.kind === "failed" ? (
        <p className="notice notice-error wrap" role="alert">
          {phase.message}
        </p>
      ) : working ? (
        <>
          <p className="tune-up-progress">
            {phase.kind === "repairing"
              ? "Repairing books and tidying genres…"
              : phase.kind === "looking"
                ? `Looking up ${Math.min(phase.done + 1, books.length)} of ${books.length}${phase.title ? `: ${phase.title}` : "…"}`
                : "Checking what's left…"}
          </p>
          <progress
            className="enhance-progress"
            aria-label="Tune up progress"
            value={phase.kind === "looking" ? phase.done : undefined}
            max={books.length}
          />
          <p className="muted">
            You can close this at any time. Everything fixed so far is saved.
          </p>
        </>
      ) : (
        <>
          <p>
            Goes through all {plural(books.length, "book")} and fixes everything
            it can. It can take several minutes for a large library.
          </p>
          <div className="tune-up-plan">
            <section>
              <h3>Fixed for you</h3>
              <ul>
                <li>Broken links and cover pages</li>
                <li>Genres with different spellings</li>
                <li>Authors, series, genres and descriptions it's sure of</li>
              </ul>
            </section>
            <section>
              <h3>You decide</h3>
              <ul>
                <li>Duplicate copies</li>
                <li>Details it isn't sure of</li>
                <li>New or sharper covers</li>
              </ul>
            </section>
          </div>
          <p className="muted">
            Your original files aren't changed. To undo what's fixed for you,
            use Revert changes in Library tools.
          </p>
        </>
      )}
      <div className="form-actions">
        <button className="secondary" onClick={onClose}>
          {phase.kind === "start" ? "Cancel" : working ? "Stop" : "Close"}
        </button>
        {phase.kind === "start" && (
          <button className="primary" autoFocus onClick={() => void run()}>
            Tune up
          </button>
        )}
      </div>
    </Dialog>
  );
}
