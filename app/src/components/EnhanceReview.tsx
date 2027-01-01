import { useEffect, useMemo, useState } from "react";
import type {
  BookId,
  DeviceAddress,
  ImportProgress,
  Proposal,
} from "../api/bindings";
import { coverSrc } from "../api/covers";
import { type Book, listBooks } from "../api/library";
import {
  enhanceApply,
  enhancePropose,
  onEnhanceProgress,
} from "../api/metadata";
import { getSetting, setSetting } from "../api/settings";
import {
  chooseResolved,
  countChanges,
  initialSelection,
  resolveIssue,
  selectAll,
  toAccepted,
  toggleAuthors,
  toggleGenre,
  toggleDetails,
  toggleSeries,
  withChanges,
  type Choice,
  type Selection,
} from "../enhance";
import { plainDescription, ROLES } from "../library";
import { MetadataSource } from "./MetadataSource";
import { Dialog } from "./Dialog";
import { useAnnounce } from "../a11y/announce";

interface Props {
  ids: BookId[];
  /** A connected Kobo whose series and folders are used as clues. */
  mount: DeviceAddress | null;
  onApplied: (updated: Book[]) => void;
  /** Offered once changes are saved, for books with a copy on the Kobo. */
  kobo?: {
    isOnKobo: (id: BookId) => boolean;
    update: (ids: BookId[]) => Promise<void>;
    /** Opens automatic collections. */
    collections?: () => void;
  };
  onClose: () => void;
}

type Phase =
  | { kind: "looking"; progress: ImportProgress | null }
  | {
      kind: "review";
      proposals: Proposal[];
      problems: string[];
      books: Map<BookId, Book>;
    }
  | { kind: "saving" }
  | { kind: "done"; updated: Book[] }
  | { kind: "error"; message: string };

/** Looks up metadata, lets the user pick, and saves the picks. */
export function EnhanceReview({ ids, mount, onApplied, kobo, onClose }: Props) {
  const [phase, setPhase] = useState<Phase>({
    kind: "looking",
    progress: null,
  });
  const [selection, setSelection] = useState<Selection>(new Map());
  /** The ticks as looked up, to tell them from the user's. */
  const [suggested, setSuggested] = useState(selection);

  useEffect(() => {
    let alive = true;
    const unlisten = onEnhanceProgress(
      (p) => alive && setPhase({ kind: "looking", progress: p }),
    );
    Promise.all([enhancePropose(ids, mount), listBooks()])
      .then(([all, library]) => {
        if (!alive) return;
        const proposals = withChanges(all);
        const problems = [...new Set(all.flatMap((p) => p.problems))];
        const books = new Map(library.map((b) => [b.id, b]));
        const ticks = initialSelection(proposals);
        setSelection(ticks);
        setSuggested(ticks);
        setPhase({ kind: "review", proposals, problems, books });
      })
      .catch((e) => alive && setPhase({ kind: "error", message: String(e) }))
      .finally(() => unlisten.then((f) => f()));
    return () => {
      alive = false;
      unlisten.then((f) => f());
    };
  }, [ids, mount]);

  const save = async (proposals: Proposal[]) => {
    setPhase({ kind: "saving" });
    try {
      const updated = await enhanceApply(toAccepted(proposals, selection));
      onApplied(updated);
      setPhase({ kind: "done", updated });
    } catch (e) {
      setPhase({ kind: "error", message: String(e) });
    }
  };

  const plural = (n: number, word: string) =>
    `${n} ${word}${n === 1 ? "" : "s"}`;
  // The outcome, not each book as it's looked up.
  useAnnounce(
    phase.kind === "review"
      ? phase.proposals.length
        ? `${plural(phase.proposals.length, "book")} can be filled in.`
        : "No new metadata found."
      : phase.kind === "done"
        ? `Updated ${plural(phase.updated.length, "book")}.`
        : null,
  );

  return (
    <Dialog
      label="Find metadata"
      className="enhance"
      onClose={phase.kind === "saving" ? null : onClose}
    >
      <div
        className="modal-head"
        data-hold-escape={
          phase.kind === "looking" ||
          (phase.kind === "review" && selection !== suggested)
            ? ""
            : undefined
        }
      >
        <div>
          <h2>Find metadata</h2>
          <p className="muted">
            {phase.kind === "looking"
              ? phase.progress
                ? `Looking up ${phase.progress.index} of ${phase.progress.total}: ${phase.progress.title}`
                : `Looking up ${plural(ids.length, "book")}…`
              : phase.kind === "review"
                ? phase.proposals.length
                  ? `${plural(phase.proposals.length, "book")} can be filled in. Unsure matches aren't ticked.`
                  : "No new metadata found."
                : phase.kind === "done"
                  ? `Updated ${plural(phase.updated.length, "book")}.`
                  : phase.kind === "saving"
                    ? "Saving…"
                    : ""}
          </p>
        </div>
      </div>

      {phase.kind === "looking" && phase.progress && (
        <progress
          className="enhance-progress"
          aria-label="Books looked up"
          value={phase.progress.index}
          max={phase.progress.total}
        />
      )}
      {phase.kind === "error" && (
        <p className="notice notice-error" role="alert">
          {phase.message}
        </p>
      )}

      {phase.kind === "review" && (
        <>
          {phase.proposals.length > 0 && (
            <div className="enhance-bulk">
              <button
                className="link"
                onClick={() => setSelection(selectAll(phase.proposals, true))}
              >
                Tick all
              </button>
              <button
                className="link"
                onClick={() => setSelection(selectAll(phase.proposals, false))}
              >
                Untick all
              </button>
            </div>
          )}
          <ul className="enhance-list">
            {phase.proposals.map((p) => {
              const book = phase.books.get(p.book_id);
              const choice = selection.get(p.book_id);
              const src = book ? coverSrc(book) : null;
              return (
                <li key={p.book_id}>
                  <span className="thumb">
                    {src ? <img src={src} alt="" loading="lazy" /> : null}
                  </span>
                  <div className="enhance-book">
                    <div className="row-title">
                      {book?.title ?? `Book ${p.book_id}`}
                    </div>
                    <div className="row-sub">{book?.authors.join(", ")}</div>
                    <ProposalChanges
                      proposal={p}
                      book={book}
                      choice={choice}
                      onToggleAuthors={() =>
                        setSelection((s) => toggleAuthors(s, p.book_id))
                      }
                      onToggleSeries={() =>
                        setSelection((s) => toggleSeries(s, p.book_id))
                      }
                      onToggleGenre={(g) =>
                        setSelection((s) => toggleGenre(s, p.book_id, g))
                      }
                      onToggleDetails={() =>
                        setSelection((s) => toggleDetails(s, p.book_id))
                      }
                      onResolveIssue={async (issue) => {
                        const resolved = await resolveIssue(
                          p.book_id,
                          issue,
                          mount,
                        );
                        if (!withChanges([resolved]).length) {
                          throw new Error(
                            "No new metadata found for this issue.",
                          );
                        }
                        setSelection((current) =>
                          chooseResolved(current, resolved),
                        );
                        setPhase((current) =>
                          current.kind === "review"
                            ? {
                                ...current,
                                proposals: current.proposals.map((candidate) =>
                                  candidate.book_id === p.book_id
                                    ? resolved
                                    : candidate,
                                ),
                              }
                            : current,
                        );
                      }}
                    />
                  </div>
                </li>
              );
            })}
          </ul>
          {phase.problems.length > 0 && (
            <p className="muted enhance-problems">
              Some sources didn't answer: {phase.problems.join("; ")}
            </p>
          )}
          {ids.some((id) => phase.books.get(id)?.kind === "book") && (
            <GoogleKey />
          )}
          <div className="form-actions">
            <button className="secondary" onClick={onClose}>
              Cancel
            </button>
            <button
              className="primary"
              disabled={countChanges(selection) === 0}
              onClick={() => save(phase.proposals)}
            >
              {`Save ${plural(countChanges(selection), "change")}`}
            </button>
          </div>
        </>
      )}

      {phase.kind === "done" && (
        <DoneActions updated={phase.updated} kobo={kobo} onClose={onClose} />
      )}
      {(phase.kind === "error" || phase.kind === "looking") && (
        <div className="form-actions">
          <button className="secondary" onClick={onClose}>
            {phase.kind === "looking" ? "Cancel" : "Close"}
          </button>
        </div>
      )}
    </Dialog>
  );
}

/** The ticks for one book's proposed metadata. */
export function ProposalChanges({
  proposal,
  book,
  choice,
  onToggleAuthors,
  onToggleSeries,
  onToggleGenre,
  onToggleDetails,
  onResolveIssue,
}: {
  proposal: Proposal;
  book: Book | undefined;
  choice: Choice | undefined;
  onToggleAuthors: () => void;
  onToggleSeries: () => void;
  onToggleGenre: (genre: string) => void;
  onToggleDetails: () => void;
  onResolveIssue: (issue: number) => Promise<void>;
}) {
  const { authors, series, genres, details, record } = proposal;
  const numberOnly = !!book?.series && !!series?.index;
  const [showSynopsis, setShowSynopsis] = useState(false);
  const description =
    details?.description && plainDescription(details.description);
  return (
    <>
      {!!proposal.issues?.length && (
        <IssuePicker issues={proposal.issues} onResolve={onResolveIssue} />
      )}
      {authors && (
        <label className="enhance-change">
          <input
            type="checkbox"
            checked={choice?.authors ?? false}
            onChange={onToggleAuthors}
          />
          <span className="enhance-field">Author</span>
          <span>{authors.names.join(", ")}</span>
          <span className="muted">{authors.sources.join(", ")}</span>
          {!authors.confident && <span className="unsure">unsure</span>}
        </label>
      )}
      {series && (
        <label className="enhance-change">
          <input
            type="checkbox"
            checked={choice?.series ?? false}
            onChange={onToggleSeries}
          />
          <span className="enhance-field">
            {numberOnly ? "Series number" : "Series"}
          </span>
          <span>
            {numberOnly ? series.index : series.name}
            {!numberOnly && series.index ? ` #${series.index}` : ""}
          </span>
          <span className="muted">{series.source}</span>
          {!series.confident && <span className="unsure">unsure</span>}
        </label>
      )}
      {genres.length > 0 && !!book?.tags.length && (
        <div className="row-sub">
          <strong>Current tags</strong> {book.tags.join(", ")}
        </div>
      )}
      {genres.map((g) => (
        <label key={g.name} className="enhance-change">
          <input
            type="checkbox"
            checked={choice?.genres.has(g.name) ?? false}
            onChange={() => onToggleGenre(g.name)}
          />
          <span className="enhance-field">Genre</span>
          <span>{g.name}</span>
          <span className="muted">{g.sources.join(", ")}</span>
          {!g.confident && <span className="unsure">unsure</span>}
        </label>
      ))}
      {details && (
        <div className="enhance-details">
          <label className="enhance-change">
            <input
              type="checkbox"
              checked={choice?.details ?? false}
              onChange={onToggleDetails}
            />
            <span className="enhance-field">
              {!record
                ? "Description"
                : record.catalog === "mangainfo"
                  ? "Manga details"
                  : "Issue details"}
            </span>
            {details.source && <span className="muted">{details.source}</span>}
            {!details.confident && <span className="unsure">Review</span>}
          </label>
          {details.contributors.map((c) => (
            <div key={`${c.name}:${c.role}`}>
              {c.name} ·{" "}
              {ROLES.find(([code]) => code === c.role)?.[1] ?? c.role}
            </div>
          ))}
          {details.publisher && (
            <div>
              <strong>Publisher</strong> {details.publisher}
            </div>
          )}
          {description && (
            <>
              <button
                className="link"
                aria-expanded={showSynopsis}
                onClick={() => setShowSynopsis(!showSynopsis)}
              >
                {record
                  ? showSynopsis
                    ? "Hide synopsis"
                    : "Read synopsis"
                  : showSynopsis
                    ? "Hide description"
                    : "Read description"}
              </button>
              {showSynopsis && <p>{description}</p>}
            </>
          )}
        </div>
      )}
      {record && <MetadataSource {...record} />}
    </>
  );
}

function IssuePicker({
  issues,
  onResolve,
}: {
  issues: NonNullable<Proposal["issues"]>;
  onResolve: (issue: number) => Promise<void>;
}) {
  const [issue, setIssue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  return (
    <div className="enhance-details">
      <div className="enhance-issue">
        <select
          aria-label="Metron issue"
          data-hold-escape={issue || busy ? "" : undefined}
          value={issue}
          onChange={(event) => setIssue(event.target.value)}
          disabled={busy}
        >
          <option value="">Choose a Metron issue</option>
          {issues.map(({ id, title }) => (
            <option key={id} value={id}>
              {title}
            </option>
          ))}
        </select>
        <button
          className="secondary"
          disabled={!issue || busy}
          onClick={() => {
            setBusy(true);
            setError("");
            onResolve(Number(issue))
              .catch((reason: unknown) => setError(String(reason)))
              .finally(() => setBusy(false));
          }}
        >
          {busy ? "Looking up…" : "Look up issue"}
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

function DoneActions({
  updated,
  kobo,
  onClose,
}: {
  updated: Book[];
  kobo: Props["kobo"];
  onClose: () => void;
}) {
  const onKobo = useMemo(
    () =>
      kobo ? updated.filter((b) => kobo.isOnKobo(b.id)).map((b) => b.id) : [],
    [updated, kobo],
  );
  const [state, setState] = useState<"idle" | "updating" | "updated" | string>(
    "idle",
  );
  return (
    <>
      {kobo && onKobo.length > 0 && (
        <p className="muted">
          {state === "updated"
            ? "Your Kobo has the changes. Eject it to see them."
            : `${onKobo.length} of these ${onKobo.length === 1 ? "is" : "are"} on your Kobo. Update ${onKobo.length === 1 ? "it" : "them"} so the Kobo shows the new series; reading progress is kept.`}
        </p>
      )}
      {state !== "idle" && state !== "updating" && state !== "updated" && (
        <p className="notice notice-error" role="alert">
          {state}
        </p>
      )}
      <div className="form-actions">
        {kobo?.collections && (
          <button className="link" onClick={kobo.collections}>
            Make collections from series and genres…
          </button>
        )}
        <span className="spacer" />
        {kobo && onKobo.length > 0 && state !== "updated" && (
          <button
            className="secondary"
            disabled={state === "updating"}
            data-hold-escape={state === "updating" ? "" : undefined}
            onClick={() => {
              setState("updating");
              kobo
                .update(onKobo)
                .then(() => setState("updated"))
                .catch((e) => setState(String(e)));
            }}
          >
            {state === "updating"
              ? "Updating…"
              : `Update ${onKobo.length} on Kobo`}
          </button>
        )}
        <button className="primary" onClick={onClose} autoFocus>
          Done
        </button>
      </div>
    </>
  );
}

/** Optional Google Books API key; more categories for more books. */
function GoogleKey() {
  const [open, setOpen] = useState(false);
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState<boolean | null>(null);

  useEffect(() => {
    getSetting("google_books_key")
      .then((k) => setSaved(!!k))
      .catch(() => setSaved(false));
  }, []);

  if (saved === null) return null;
  if (!open)
    return (
      <p className="muted enhance-key">
        {saved
          ? "Google Books is used with your API key. "
          : "Add a free Google Books API key to find genres and descriptions for more books. "}
        <button className="link" onClick={() => setOpen(true)}>
          {saved ? "Change key" : "Add key"}
        </button>
      </p>
    );
  return (
    <form
      className="enhance-key"
      onSubmit={(e) => {
        e.preventDefault();
        setSetting("google_books_key", value || null).then(() => {
          setSaved(!!value);
          setOpen(false);
        });
      }}
    >
      <input
        type="password"
        aria-label="Google Books API key"
        data-hold-escape={value ? "" : undefined}
        placeholder="Google Books API key (used from the next lookup)"
        value={value}
        onChange={(e) => setValue(e.target.value)}
        autoFocus
      />
      <button className="secondary" type="submit">
        {value ? "Save" : "Remove key"}
      </button>
    </form>
  );
}
