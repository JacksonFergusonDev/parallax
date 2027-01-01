import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { BookId, DeviceAddress, Proposal, Sent } from "../api/bindings";
import { coverSrc, setCoverFromUrl } from "../api/covers";
import { type Book, updateBook } from "../api/library";
import {
  enhanceApply,
  enhancePropose,
  onEnhanceProgress,
} from "../api/metadata";
import { getSetting, setSetting } from "../api/settings";
import { dismissDuplicates } from "../api/upkeep";
import { TransferProgress } from "./TransferProgress";
import { BatchTransferBar } from "./BatchTransferBar";
import type { BatchTransferProgress } from "../transferEstimate";
import { BookProgressBar } from "./BookProgressBar";
import { useBookProgress, type PrepareRemoval } from "../bookProgress";
import { libraryReviewGroups } from "../duplicates";
import {
  chooseResolved,
  countChanges,
  initialSelection,
  resolveIssue,
  toAccepted,
  toggleAuthors,
  toggleGenre,
  toggleDetails,
  toggleSeries,
  type Selection,
} from "../enhance";
import { GENRES } from "../genres";
import {
  coverIds,
  findBetterCover,
  initialSend,
  lacksGenre,
  manualIds,
  onlySending,
  plural,
  reviewProposals,
  reviewSteps,
  sendableIds,
  STEP_NAMES,
  summaryLines,
  type CoverSearch,
  type Lookup,
  type ReviewBatch,
  type Step,
} from "../importReview";
import { fromForm, sendStatusLabel, toForm, type SendStatus } from "../library";
import { CoverPicker } from "./CoverPicker";
import { DuplicateReview, type ReviewGroup } from "./DuplicateReview";
import { ProposalChanges } from "./EnhanceReview";
import { GeneratedCover } from "./GeneratedCover";
import type { TunedUp } from "./TuneUp";
import { UpscaleReview } from "./UpscaleReview";
import { Dialog } from "./Dialog";

export const REVIEW_SETTING = "review_on_add";

/** Why the books are being reviewed. */
export type Purpose =
  | { kind: "added" }
  /** What tuning up the library couldn't settle by itself. */
  | ({ kind: "tune-up" } & Pick<TunedUp, "fixed" | "proposals" | "problems">)
  /** Choosing better covers, from Check library. */
  | { kind: "covers" };

const ADDED: Purpose = { kind: "added" };

interface Props {
  batch: ReviewBatch;
  purpose?: Purpose;
  books: Map<BookId, Book>;
  /** A connected Kobo whose series and folders are used as clues. */
  mount: DeviceAddress | null;
  canUpscale: boolean;
  onKobo: (id: BookId) => boolean;
  /** A connected Kobo that books can be sent to. */
  kobo: {
    name: string;
    send: (ids: BookId[]) => Promise<Sent | null>;
  } | null;
  /** Progress of books being sent, by book. */
  statuses: Record<BookId, SendStatus>;
  batchTransfer: BatchTransferProgress | null;
  prepareRemove: PrepareRemoval<BookId>;
  /** Something was saved; the library should be reloaded. */
  onChanged: () => void;
  onClose: () => void;
}

type Screen = "summary" | Step | "upscale" | "done";

type CoverChoice = "keep" | "use" | "upscale";

interface CoverRow extends CoverSearch {
  choice: CoverChoice;
  /** Chosen in the picker, in place of `best`. */
  picked: string | null;
}

/** Details typed in for one book; only the fields it needs. */
interface ManualEdit {
  title?: string;
  author?: string;
  genre?: string;
}

const ORDER: Step[] = ["duplicates", "metadata", "covers", "send"];

/** A book's cover, or the stand-in the library shows without one. */
function CoverImage({ book, src }: { book?: Book; src?: string | null }) {
  const shown = src ?? (book ? coverSrc(book) : null);
  return shown ? (
    <img src={shown} alt="" loading="lazy" draggable={false} />
  ) : (
    <GeneratedCover title={book?.title ?? ""} size="mini" />
  );
}

/** Where the review has got to, by name. */
function StepTracker({ steps, current }: { steps: Step[]; current: Step }) {
  const position = steps.indexOf(current);
  return (
    <ol className="review-tracker" aria-label="Review steps">
      {steps.map((step, i) => (
        <li
          key={step}
          className={
            i === position ? "current" : i < position ? "finished" : ""
          }
          aria-current={i === position ? "step" : undefined}
        >
          <span className="review-tracker-number">
            {i < position ? "✓" : i + 1}
          </span>
          {STEP_NAMES[step]}
        </li>
      ))}
    </ol>
  );
}

/**
 * Says what was found in books just added, or left over from tuning up the
 * library, then walks through one kind of
 * decision at a time. The books are already in the library, and each step
 * saves as it's left, so closing at any point loses nothing.
 */
export function ImportReview({
  batch,
  purpose = ADDED,
  books,
  mount,
  canUpscale,
  onKobo,
  kobo,
  statuses,
  batchTransfer,
  prepareRemove,
  onChanged,
  onClose,
}: Props) {
  const { ids, review } = batch;
  const sendOnly = purpose.kind === "added" && onlySending(batch);
  const tuneUp = purpose.kind === "tune-up" ? purpose : null;
  const [screen, setScreen] = useState<Screen>(
    sendOnly ? "send" : purpose.kind === "covers" ? "covers" : "summary",
  );
  const [lookup, setLookup] = useState<Lookup>(
    sendOnly || purpose.kind !== "added"
      ? {
          kind: "done",
          proposals: tuneUp ? reviewProposals(tuneUp.proposals, review) : [],
          problems: tuneUp?.problems ?? [],
        }
      : { kind: "running", done: 0, total: 0, title: "" },
  );
  const [selection, setSelection] = useState<Selection>(new Map());
  /** The ticks as looked up, to tell them from the user's. */
  const [suggested, setSuggested] = useState(selection);
  const [edits, setEdits] = useState<Map<BookId, ManualEdit>>(new Map());
  const [covers, setCovers] = useState<Map<BookId, CoverRow>>(new Map());
  const [picking, setPicking] = useState<BookId | null>(null);
  const [removed, setRemoved] = useState<Set<BookId>>(new Set());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState({
    details: 0,
    covers: 0,
    upscaled: 0,
    sent: 0,
  });
  const [unsent, setUnsent] = useState<string[]>([]);
  const [filingError, setFilingError] = useState<string | null>(null);
  const [toSend, setToSend] = useState(() =>
    initialSend(sendableIds(batch, new Set(), onKobo), review),
  );
  const [suggestedSend] = useState(toSend);
  const [sending, setSending] = useState(false);
  /** Set when the duplicates step opens, so refreshes don't reshuffle it. */
  const [duplicateGroups, setDuplicateGroups] = useState<Promise<
    ReviewGroup<BookId>[]
  > | null>(null);

  const searchCover = useCallback(async (id: BookId) => {
    const search = await findBetterCover(id);
    // A cover is only ever replaced by choosing another one for that book.
    setCovers((c) =>
      new Map(c).set(id, { ...search, choice: "keep", picked: null }),
    );
  }, []);

  // Looks everything up as soon as the window opens, so the answers are
  // there by the time they're needed. Nothing is saved without the user.
  useEffect(() => {
    if (sendOnly) return;
    let alive = true;
    const unlisten = onEnhanceProgress((p) => {
      if (alive)
        setLookup({
          kind: "running",
          done: p.index,
          total: p.total,
          title: p.title,
        });
    });
    (async () => {
      if (purpose.kind === "added")
        try {
          const all = await enhancePropose(ids, mount);
          if (!alive) return;
          const proposals = reviewProposals(all, review);
          const ticks = initialSelection(proposals);
          setSelection(ticks);
          setSuggested(ticks);
          setLookup({
            kind: "done",
            proposals,
            problems: [...new Set(all.flatMap((p: Proposal) => p.problems))],
          });
        } catch (e) {
          if (alive) setLookup({ kind: "failed", message: String(e) });
        }
      unlisten.then((f) => f());
      // Covers after lookups: both spend the same services' allowances.
      for (const id of coverIds(review)) {
        if (!alive) return;
        await searchCover(id);
      }
    })();
    return () => {
      alive = false;
      unlisten.then((f) => f());
    };
  }, [ids, review, mount, purpose.kind, searchCover, sendOnly]);

  const wanted = useMemo(() => coverIds(review, removed), [review, removed]);
  const searched = wanted.every((id) => covers.has(id));
  const offerable = wanted.some((id) => {
    const row = covers.get(id);
    return row && (row.best || (canUpscale && row.current !== null));
  });
  /** Books another cover was clicked for. */
  const replacing = wanted.filter(
    (id) => covers.get(id)?.choice === "use",
  ).length;
  const upscaling = wanted.filter(
    (id) => covers.get(id)?.choice === "upscale",
  ).length;
  const betterCovers = searched
    ? wanted.filter((id) => covers.get(id)?.best).length
    : null;
  // Typing in a genre for every book that has none is a lot to ask of a whole
  // library.
  const asks = tuneUp ? "names" : "all";
  const sendable = sendableIds(batch, removed, onKobo);
  // Books stay listed once sent, when they've become "on the Kobo".
  const [sendList] = useState(() => sendable);
  const steps = reviewSteps(
    batch,
    lookup,
    removed,
    offerable ? true : searched ? false : null,
    kobo !== null && sendable.length > 0,
    asks,
  );
  const fixes = steps.filter((s) => s !== "send");

  const title = useCallback(
    (id: BookId) => books.get(id)?.title ?? `Book ${id}`,
    [books],
  );

  // Ends the review once. A save can finish after the window has gone, and a
  // second call would drop the next review waiting.
  const closed = useRef(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);
  const finish = () => {
    if (closed.current) return;
    closed.current = true;
    onClose();
  };

  /** Moves past `from`, ending the review when nothing's left. */
  const advance = (from: Screen, changes = done) => {
    if (closed.current) return;
    const position = ORDER.indexOf(from as Step);
    const next = steps.find((s) => ORDER.indexOf(s) > position);
    if (next) setScreen(next);
    else if (
      changes.details + changes.covers + changes.upscaled + changes.sent > 0 ||
      removed.size > 0
    )
      setScreen("done");
    else finish();
  };

  const [removeOperation, runBookOperation] = useBookProgress();
  const prepareReviewRemoval: PrepareRemoval<BookId> = async (target) => {
    const removal = await prepareRemove(target);
    if (!removal) return null;
    return {
      ...removal,
      run: async (report) => {
        await removal.run(report);
        setRemoved((r) => new Set([...r, ...target]));
        onChanged();
      },
    };
  };

  const asking = useRef(false);
  const removeWarned = async (target: BookId[]) => {
    // The question can take a moment to appear.
    if (asking.current) return;
    asking.current = true;
    try {
      const removal = await prepareReviewRemoval(target);
      if (removal)
        await runBookOperation("Removing", removal.run, removal.starting);
    } catch (e) {
      setError(String(e));
    } finally {
      asking.current = false;
    }
  };

  const proposals =
    lookup.kind === "done"
      ? reviewProposals(lookup.proposals, review, removed)
      : [];
  const manual = manualIds(review, lookup, removed, asks);
  // Tuning up says once how many matches are unsure, series and genres included.
  const lines = summaryLines(
    batch,
    lookup,
    removed,
    betterCovers,
    title,
  ).filter(
    (line) => !tuneUp || (line.key !== "series" && line.key !== "genres"),
  );
  const tracker =
    steps.includes(screen as Step) && purpose.kind !== "covers" ? (
      <StepTracker steps={steps} current={screen as Step} />
    ) : null;

  const sendBooks = async () => {
    if (!kobo) return;
    setSending(true);
    setError(null);
    try {
      const sent = await kobo.send(sendList.filter((id) => toSend.has(id)));
      if (!sent) return;
      const { outcomes } = sent;
      const failed = outcomes.filter((o) => "Err" in o.result);
      const changes = { ...done, sent: outcomes.length - failed.length };
      setDone(changes);
      setUnsent(
        failed.map((o) =>
          o.book_id === null
            ? o.source
            : (books.get(o.book_id)?.title ?? o.source),
        ),
      );
      setFilingError(sent.filing_error);
      setScreen("done");
    } catch (e) {
      setError(String(e));
    } finally {
      setSending(false);
    }
  };

  const saveDetails = async () => {
    setSaving(true);
    setError(null);
    try {
      const accepted = toAccepted(proposals, selection);
      const saved = new Map(books);
      const updated = accepted.length ? await enhanceApply(accepted) : [];
      for (const b of updated) saved.set(b.id, b);
      const changed = new Set(updated.map((b) => b.id));
      const renamed: BookId[] = [];
      for (const [id, edit] of edits) {
        const book = saved.get(id);
        if (!book) continue;
        const form = toForm(book);
        const typed = edit.genre?.trim();
        const next = {
          ...form,
          title: edit.title?.trim() || form.title,
          authors:
            (!selection.get(id)?.authors && edit.author?.trim()) ||
            form.authors,
          genres: typed ? [...form.genres, typed] : form.genres,
        };
        const same =
          next.title === form.title && next.authors === form.authors && !typed;
        if (same) continue;
        await updateBook(id, fromForm(next));
        changed.add(id);
        if (next.title !== form.title || next.authors !== form.authors)
          renamed.push(id);
      }
      const changes = { ...done, details: changed.size };
      setDone(changes);
      if (changed.size) onChanged();
      // Covers found under the old title or author may be wrong, or missing.
      const again = renamed.filter((id) => wanted.includes(id));
      setCovers((c) => {
        const kept = new Map(c);
        for (const id of again) kept.delete(id);
        return kept;
      });
      void (async () => {
        for (const id of again) await searchCover(id);
      })();
      advance("metadata", changes);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const saveCovers = async () => {
    setSaving(true);
    setError(null);
    try {
      let replaced = 0;
      for (const id of wanted) {
        const row = covers.get(id);
        const url = row?.picked ?? row?.best?.candidate.url;
        if (row?.choice !== "use" || !url) continue;
        await setCoverFromUrl(id, url);
        replaced++;
      }
      const changes = { ...done, covers: replaced };
      setDone(changes);
      if (replaced) onChanged();
      const upscale = wanted.filter(
        (id) => covers.get(id)?.choice === "upscale",
      );
      if (upscale.length) setScreen("upscale");
      else advance("covers", changes);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const start = () => {
    if (steps[0] === "duplicates")
      setDuplicateGroups(
        Promise.resolve(
          libraryReviewGroups(review.duplicates, books, onKobo, coverSrc),
        ),
      );
    setScreen(steps[0]);
  };

  if (screen === "duplicates" && duplicateGroups)
    return (
      <DuplicateReview
        place="library"
        step={tracker}
        groups={duplicateGroups}
        prepareRemove={prepareReviewRemoval}
        dismiss={(key) => dismissDuplicates(key, null)}
        onChanged={onChanged}
        onClose={() => advance("duplicates")}
      />
    );

  if (screen === "upscale")
    return (
      <UpscaleReview
        books={wanted.flatMap((id) => {
          const book = books.get(id);
          return book && covers.get(id)?.choice === "upscale" ? [book] : [];
        })}
        onChanged={() => {
          setDone((d) => ({ ...d, upscaled: d.upscaled + 1 }));
          onChanged();
        }}
        onClose={() => advance("covers")}
        step={
          purpose.kind === "covers" ? undefined : (
            <StepTracker steps={steps} current="covers" />
          )
        }
      />
    );

  const added = ids.length - removed.size;
  // What closing now would throw away: lookups still running, anything typed
  // or ticked, and what tuning up left to decide.
  const unsaved =
    screen !== "done" &&
    (lookup.kind === "running" ||
      !searched ||
      edits.size > 0 ||
      selection !== suggested ||
      toSend !== suggestedSend ||
      [...covers.values()].some((c) => c.choice !== "keep" || c.picked) ||
      (tuneUp !== null && fixes.length > 0));
  return (
    <>
      <Dialog
        label={
          tuneUp
            ? "Tune up library"
            : purpose.kind === "covers"
              ? "Better covers"
              : "Review new books"
        }
        className="enhance import-review review-large"
        onClose={saving || sending || removeOperation !== null ? null : finish}
        backdropCloses={false}
      >
        {tracker}
        <div className="modal-head" data-hold-escape={unsaved ? "" : undefined}>
          <div>
            <h2>
              {screen === "summary"
                ? tuneUp
                  ? "Your library is tuned up"
                  : added > 0
                    ? `${plural(added, "book")} added`
                    : "Nothing was added"
                : screen === "metadata"
                  ? "Check the book details"
                  : screen === "covers"
                    ? "Choose your covers"
                    : screen === "send"
                      ? "Send to your Kobo?"
                      : "All done"}
            </h2>
            <p className="muted">
              {screen === "summary"
                ? tuneUp
                  ? steps.length > 0
                    ? "Here's what was fixed, and what needs you to decide."
                    : "Here's what was fixed. There's nothing to decide."
                  : added > 0
                    ? "They're in your library. Here's what could be better."
                    : "Here's what went wrong."
                : screen === "metadata"
                  ? tuneUp
                    ? "Tick what's right. Nothing is saved until you continue."
                    : "Ticked items are sure matches. Nothing is saved until you continue."
                  : screen === "covers"
                    ? "A book keeps its cover unless you click another one for it."
                    : screen === "send"
                      ? kobo
                        ? `Your ${kobo.name} is connected. Untick anything you don't want on it.`
                        : "Your Kobo isn't connected any more."
                      : done.sent > 0
                        ? "Eject your Kobo and unplug it to import the new books."
                        : "Your books are ready."}
            </p>
          </div>
          <button
            className="icon"
            aria-label="Close"
            disabled={saving || sending || removeOperation !== null}
            onClick={finish}
          >
            ×
          </button>
        </div>

        {removeOperation && <BookProgressBar operation={removeOperation} />}
        {error && (
          <p className="notice notice-error" role="alert">
            {error}
          </p>
        )}

        {screen === "summary" && (
          <>
            <ul className="review-summary">
              {tuneUp?.fixed.map((line) => (
                <li key={line}>
                  <div className="review-line">✓ {line}</div>
                </li>
              ))}
              {tuneUp && !tuneUp.fixed.length && !steps.length && (
                <li>Everything was already in order.</li>
              )}
              {tuneUp && proposals.length > 0 && (
                <li>
                  <div>
                    <div className="review-line">
                      {plural(proposals.length, "book")} might have more details
                    </div>
                    <div className="muted">
                      These matches aren't certain, so check them first.
                    </div>
                  </div>
                </li>
              )}
              {lines.map((line) => (
                <li key={line.key} className={line.warning ? "warning" : ""}>
                  <div>
                    <div className="review-line">{line.text}</div>
                    <div className="muted">{line.advice}</div>
                  </div>
                  {line.removable && (
                    <button
                      className="link"
                      disabled={removeOperation !== null}
                      onClick={() => removeWarned(line.removable ?? [])}
                    >
                      Remove
                    </button>
                  )}
                </li>
              ))}
            </ul>
            {tuneUp && lookup.kind === "done" && lookup.problems.length > 0 && (
              <p className="muted enhance-problems">
                Some sources didn't answer: {lookup.problems.join("; ")}
              </p>
            )}
            <div className="form-actions review-actions">
              {!tuneUp && <ReviewOnAdd />}
              <span className="spacer" />
              {fixes.length > 0 ? (
                <>
                  <button
                    className="secondary"
                    disabled={removeOperation !== null}
                    onClick={() =>
                      steps.includes("send") ? setScreen("send") : finish()
                    }
                  >
                    {tuneUp ? "Not now" : "Keep as is"}
                  </button>
                  <button
                    className="primary"
                    disabled={removeOperation !== null}
                    autoFocus
                    onClick={start}
                  >
                    Review
                  </button>
                </>
              ) : steps.includes("send") ? (
                <button
                  className="primary"
                  disabled={removeOperation !== null}
                  autoFocus
                  onClick={start}
                >
                  Continue
                </button>
              ) : (
                <button
                  className="primary"
                  disabled={removeOperation !== null}
                  autoFocus
                  onClick={finish}
                >
                  Done
                </button>
              )}
            </div>
          </>
        )}

        {screen === "metadata" && (
          <>
            {lookup.kind === "running" && (
              <>
                <p className="muted">
                  {lookup.total
                    ? `Looking up ${lookup.done} of ${lookup.total}: ${lookup.title}`
                    : "Looking up your books…"}
                </p>
                <progress
                  className="enhance-progress"
                  aria-label="Books looked up"
                  value={lookup.done}
                  max={lookup.total || 1}
                />
              </>
            )}
            {lookup.kind !== "running" &&
              proposals.length + manual.length === 0 && (
                <p className="muted modal-empty">
                  Nothing to fill in for these books.
                </p>
              )}
            <ul className="enhance-list">
              {[
                ...new Set([...proposals.map((p) => p.book_id), ...manual]),
              ].map((id) => {
                const book = books.get(id);
                const proposal = proposals.find((p) => p.book_id === id);
                const edit = edits.get(id) ?? {};
                const change = (patch: ManualEdit) =>
                  setEdits((e) => new Map(e).set(id, { ...edit, ...patch }));
                const has = (issue: string) =>
                  review.findings.some(
                    (f) => f.book_id === id && f.issue === issue,
                  );
                return (
                  <li key={id}>
                    <span className="thumb">
                      <CoverImage book={book} />
                    </span>
                    <div className="enhance-book">
                      <div className="row-title">{title(id)}</div>
                      <div className="row-sub">{book?.authors.join(", ")}</div>
                      {proposal && (
                        <ProposalChanges
                          proposal={proposal}
                          book={book}
                          choice={selection.get(id)}
                          onToggleAuthors={() =>
                            setSelection((s) => toggleAuthors(s, id))
                          }
                          onToggleSeries={() =>
                            setSelection((s) => toggleSeries(s, id))
                          }
                          onToggleGenre={(g) =>
                            setSelection((s) => toggleGenre(s, id, g))
                          }
                          onToggleDetails={() =>
                            setSelection((s) => toggleDetails(s, id))
                          }
                          onResolveIssue={async (issue) => {
                            const [resolved] = reviewProposals(
                              [await resolveIssue(id, issue, mount)],
                              review,
                              removed,
                            );
                            if (!resolved)
                              throw new Error(
                                "No new metadata found for this issue.",
                              );
                            setSelection((current) =>
                              chooseResolved(current, resolved),
                            );
                            setLookup((current) =>
                              current.kind === "done"
                                ? {
                                    ...current,
                                    proposals: current.proposals.map(
                                      (candidate) =>
                                        candidate.book_id === id
                                          ? resolved
                                          : candidate,
                                    ),
                                  }
                                : current,
                            );
                          }}
                        />
                      )}
                      {has("title_from_file") && (
                        <label className="review-field">
                          <span className="enhance-field">Title</span>
                          <input
                            value={edit.title ?? book?.title ?? ""}
                            onChange={(e) => change({ title: e.target.value })}
                          />
                        </label>
                      )}
                      {has("no_author") && !selection.get(id)?.authors && (
                        <label className="review-field">
                          <span className="enhance-field">Author</span>
                          <input
                            value={edit.author ?? ""}
                            placeholder="Author's name"
                            onChange={(e) => change({ author: e.target.value })}
                          />
                        </label>
                      )}
                      {!tuneUp &&
                        lookup.kind !== "running" &&
                        lacksGenre(review, removed).includes(id) &&
                        !proposal?.genres.length && (
                          <label className="review-field">
                            <span className="enhance-field">Genre</span>
                            <input
                              list="review-genres"
                              value={edit.genre ?? ""}
                              placeholder="Nothing found online; add one?"
                              onChange={(e) =>
                                change({ genre: e.target.value })
                              }
                            />
                          </label>
                        )}
                    </div>
                  </li>
                );
              })}
            </ul>
            <datalist id="review-genres">
              {GENRES.map((g) => (
                <option key={g} value={g} />
              ))}
            </datalist>
            {lookup.kind === "failed" && (
              <p className="muted enhance-problems">
                Couldn't look books up: {lookup.message}
              </p>
            )}
            {lookup.kind === "done" && lookup.problems.length > 0 && (
              <p className="muted enhance-problems">
                Some sources didn't answer: {lookup.problems.join("; ")}
              </p>
            )}
            <div className="form-actions">
              <button
                className="secondary"
                disabled={saving}
                onClick={() => advance("metadata")}
              >
                Skip this step
              </button>
              <button
                className="primary"
                autoFocus
                disabled={saving || lookup.kind === "running"}
                onClick={saveDetails}
              >
                {saving
                  ? "Saving…"
                  : countChanges(selection) + edits.size > 0
                    ? "Save and continue"
                    : "Continue"}
              </button>
            </div>
          </>
        )}

        {screen === "covers" && (
          <>
            {searched && !offerable && (
              <p className="muted modal-empty">No better covers were found.</p>
            )}
            <ul className="review-covers">
              {wanted.map((id) => {
                const book = books.get(id);
                const row = covers.get(id);
                const set = (patch: Partial<CoverRow>) =>
                  row &&
                  setCovers((c) => new Map(c).set(id, { ...row, ...patch }));
                const offered = row?.picked ?? row?.best?.candidate.url ?? null;
                return (
                  <li key={id}>
                    <div className="row-title">{title(id)}</div>
                    <div className="row-sub">{book?.authors.join(", ")}</div>
                    <div className="review-cover-options">
                      <CoverOption
                        label="Current cover"
                        detail={
                          row?.current
                            ? `${row.currentWidth}×${row.current}`
                            : "None yet"
                        }
                        selected={row?.choice === "keep"}
                        onSelect={() => set({ choice: "keep" })}
                      >
                        <CoverImage book={book} />
                      </CoverOption>
                      {!row ? (
                        <div className="review-cover-searching muted">
                          Searching for covers…
                        </div>
                      ) : (
                        <>
                          {offered && (
                            <CoverOption
                              label="New cover"
                              detail={
                                row.picked
                                  ? "Your choice"
                                  : `${row.best?.candidate.source} · ${row.best?.width}×${row.best?.height}`
                              }
                              selected={row.choice === "use"}
                              onSelect={() => set({ choice: "use" })}
                            >
                              <CoverImage book={book} src={offered} />
                            </CoverOption>
                          )}
                          {canUpscale && row.current !== null && (
                            <CoverOption
                              label="Upscaled cover"
                              detail="You'll compare it first"
                              selected={row.choice === "upscale"}
                              onSelect={() => set({ choice: "upscale" })}
                            >
                              <CoverImage book={book} />
                            </CoverOption>
                          )}
                          <button
                            className="review-cover-more"
                            onClick={() => setPicking(id)}
                          >
                            See all covers…
                          </button>
                        </>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
            <div className="form-actions">
              <button
                className="secondary"
                disabled={saving}
                onClick={() => advance("covers")}
              >
                {purpose.kind === "covers" ? "Cancel" : "Skip this step"}
              </button>
              <button
                className="primary"
                autoFocus
                disabled={saving}
                onClick={saveCovers}
              >
                {saving
                  ? "Saving…"
                  : replacing > 0 && upscaling > 0
                    ? "Save and continue"
                    : replacing > 0
                      ? `Replace ${plural(replacing, "cover")}`
                      : upscaling > 0
                        ? `Upscale ${plural(upscaling, "cover")}`
                        : "Continue"}
              </button>
            </div>
          </>
        )}

        {screen === "send" && (
          <>
            {sending && batchTransfer && (
              <BatchTransferBar progress={batchTransfer} />
            )}
            <ul
              className="enhance-list review-send"
              aria-label="Books to send"
              // Nothing in it takes focus while sending, so it must itself to
              // be scrolled by keyboard.
              tabIndex={sending ? 0 : undefined}
            >
              {sendList
                .filter((id) => !removed.has(id))
                .map((id) => {
                  const book = books.get(id);
                  const status =
                    sending && toSend.has(id) ? statuses[id] : undefined;
                  const doubtful = review.findings.find(
                    (f) =>
                      f.book_id === id &&
                      (f.issue === "damaged" || f.issue === "drm"),
                  );
                  return (
                    <li key={id}>
                      <label>
                        <input
                          type="checkbox"
                          disabled={sending}
                          checked={toSend.has(id)}
                          onChange={() =>
                            setToSend((t) => {
                              const next = new Set(t);
                              if (!next.delete(id)) next.add(id);
                              return next;
                            })
                          }
                        />
                        <span className="thumb">
                          <CoverImage book={book} />
                        </span>
                        <span className="enhance-book">
                          <span className="row-title">{title(id)}</span>
                          <span className="row-sub">
                            {book?.authors.join(", ")}
                          </span>
                          {doubtful && (
                            <span className="unsure">
                              {doubtful.issue === "drm" ? "has DRM" : "damaged"}
                            </span>
                          )}
                        </span>
                        {status && (
                          <span
                            className={`review-send-status ${status.stage === "failed" ? "notice-error" : "muted"}`}
                            title={
                              status.stage === "failed"
                                ? status.error
                                : undefined
                            }
                          >
                            {sendStatusLabel(status)}
                            {status.stage === "copying" && (
                              <TransferProgress status={status} />
                            )}
                          </span>
                        )}
                      </label>
                    </li>
                  );
                })}
            </ul>
            <div className="form-actions">
              <button
                className="secondary"
                disabled={sending}
                onClick={() => advance("send")}
              >
                {kobo ? "Not now" : "Continue"}
              </button>
              {kobo && (
                <button
                  className="primary"
                  autoFocus
                  disabled={sending || toSend.size === 0}
                  onClick={sendBooks}
                >
                  {sending ? "Sending…" : `Send ${plural(toSend.size, "book")}`}
                </button>
              )}
            </div>
          </>
        )}

        {screen === "done" && (
          <>
            <ul className="review-summary">
              {done.details > 0 && (
                <li>Updated the details of {plural(done.details, "book")}</li>
              )}
              {done.covers > 0 && (
                <li>Replaced {plural(done.covers, "cover")}</li>
              )}
              {done.upscaled > 0 && (
                <li>Upscaled {plural(done.upscaled, "cover")}</li>
              )}
              {removed.size > 0 && (
                <li>Removed {plural(removed.size, "book")}</li>
              )}
              {done.sent > 0 && (
                <li>Sent {plural(done.sent, "book")} to your Kobo</li>
              )}
              {unsent.length > 0 && (
                <li className="warning">
                  <div>
                    <div className="review-line">
                      {plural(unsent.length, "book")} couldn't be sent
                    </div>
                    <div className="muted">{unsent.join(", ")}</div>
                  </div>
                </li>
              )}
              {filingError && (
                <li className="warning">
                  <div>
                    <div className="review-line">
                      The books on your Kobo couldn't be added to collections
                    </div>
                    <div className="muted">{filingError}</div>
                  </div>
                </li>
              )}
              {done.details +
                done.covers +
                done.upscaled +
                done.sent +
                removed.size +
                unsent.length ===
                0 && <li>Nothing was changed.</li>}
            </ul>
            <div className="form-actions">
              <button className="primary" autoFocus onClick={finish}>
                Done
              </button>
            </div>
          </>
        )}
      </Dialog>
      {picking !== null && books.get(picking) && (
        <CoverPicker
          book={books.get(picking) as Book}
          onPick={async (url) => {
            const row = covers.get(picking);
            if (row)
              setCovers((c) =>
                new Map(c).set(picking, { ...row, picked: url, choice: "use" }),
              );
          }}
          onClose={() => setPicking(null)}
        />
      )}
    </>
  );
}

/** One cover to choose, big enough to judge, saying what it is. */
function CoverOption({
  label,
  detail,
  selected,
  onSelect,
  children,
}: {
  label: string;
  detail: string;
  selected: boolean;
  onSelect: () => void;
  children: ReactNode;
}) {
  return (
    <button
      className={`review-cover-option ${selected ? "selected" : ""}`}
      aria-pressed={selected}
      onClick={onSelect}
    >
      <span className="review-cover-label">{label}</span>
      <span className="review-cover-image">{children}</span>
      <span className="review-cover-detail">{detail}</span>
      <span className="review-cover-check">
        {selected ? "✓ Selected" : "\u00a0"}
      </span>
    </button>
  );
}

/** Turns the review after adding books on or off. */
export function ReviewOnAdd() {
  const [on, setOn] = useState<boolean | null>(null);

  useEffect(() => {
    let alive = true;
    getSetting(REVIEW_SETTING)
      .then((value) => alive && setOn(value !== "off"))
      .catch(() => alive && setOn(true));
    return () => {
      alive = false;
    };
  }, []);

  return (
    <label className="review-toggle">
      <input
        type="checkbox"
        disabled={on === null}
        checked={on ?? true}
        onChange={(e) => {
          const next = e.target.checked;
          setOn(next);
          void setSetting(REVIEW_SETTING, next ? null : "off");
        }}
      />
      Review books when added
    </label>
  );
}
