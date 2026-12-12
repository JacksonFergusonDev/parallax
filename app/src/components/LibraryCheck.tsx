import { useEffect, useState } from "react";
import {
  libraryCheck,
  onCheckProgress,
  repairBooks,
  type Book,
  type Finding,
  type ImportProgress,
} from "../api";
import {
  bookCount,
  canRepair,
  describeRepairs,
  findingsFor,
  FIXES,
  groupFindings,
  otherFindings,
  type FixKey,
} from "../checks";
import { plural } from "../importReview";
import { AuthorFixes } from "./AuthorFixes";
import { ReviewOnAdd } from "./ImportReview";
import { ToolArt } from "./ToolArt";

interface Props {
  books: Map<number, Book>;
  /** A connected Kobo whose folders are used as clues. */
  mount: string | null;
  /** Selects a book so its edit panel opens. */
  onShow: (id: number) => void;
  /** Starts choosing better covers for these books. */
  onCovers: (findings: Finding[]) => void;
  /** Books were repaired or given an author. */
  onChanged: () => void;
  onClose: () => void;
}

/** Checks every book, and fixes what can be fixed. */
export function LibraryCheck({
  books,
  mount,
  onShow,
  onCovers,
  onChanged,
  onClose,
}: Props) {
  const [findings, setFindings] = useState<Finding[] | null>(null);
  const [progress, setProgress] = useState<ImportProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showNotes, setShowNotes] = useState(false);
  const [open, setOpen] = useState<FixKey | null>(null);
  const [repairing, setRepairing] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  /** Counts the checks run; another runs after each fix. */
  const [round, setRound] = useState(0);

  useEffect(() => {
    let alive = true;
    const unlisten = onCheckProgress((p) => alive && setProgress(p));
    libraryCheck()
      .then(
        (found) => alive && setFindings(found),
        (e) => alive && setError(String(e)),
      )
      .finally(() => unlisten.then((stop) => stop()));
    return () => {
      alive = false;
      unlisten.then((stop) => stop());
    };
  }, [round]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  /** After a fix: say what it did, and look again for what's left. */
  const fixed = (text: string) => {
    setDone(text);
    onChanged();
    setRound((n) => n + 1);
  };

  const repair = async (ids: number[]) => {
    setRepairing(true);
    setError(null);
    try {
      await repairBooks(ids);
      fixed(
        `Repaired ${plural(ids.length, "book")}. If ${ids.length === 1 ? "it's" : "any are"} on your Kobo, update ${ids.length === 1 ? "it" : "them"} there too.`,
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setRepairing(false);
    }
  };

  const title = (id: number) => books.get(id)?.title ?? `Book ${id}`;
  const others = groupFindings(findings ? otherFindings(findings) : []);
  const problems = others.filter((g) => !g.info.note);
  const notes = others.filter((g) => g.info.note);
  const shown = showNotes ? others : problems;
  const worth = findings
    ? bookCount(
        findings.filter((f) => !notes.some((note) => note.kind === f.check)),
      )
    : 0;

  const fix = FIXES.find((f) => f.key === open);
  const listed = fix && findings ? findingsFor(fix.key, findings) : [];
  const repairable = listed
    .filter((f) => canRepair(f.repairs))
    .flatMap((f) => f.book_ids);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal library-check"
        role="dialog"
        aria-modal="true"
        aria-label="Check library"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <div>
            <h2>Check library</h2>
            <p className="muted" role="status">
              {findings === null
                ? progress
                  ? `Checking ${progress.index} of ${progress.total}…`
                  : "Checking…"
                : worth
                  ? `${plural(worth, "book")} could be better. Choose a card to see which, and fix them.`
                  : "Nothing to fix."}
            </p>
          </div>
          <button className="icon" aria-label="Close" onClick={onClose}>
            ×
          </button>
        </div>
        {error && <p className="notice notice-error wrap">{error}</p>}
        {done && <p className="notice notice-info wrap">{done}</p>}
        <div className="check-body">
          <div className="tool-grid">
            {FIXES.map((f) => {
              const count = findings
                ? bookCount(findingsFor(f.key, findings))
                : null;
              return (
                <button
                  key={f.key}
                  className="tool-card"
                  aria-expanded={open === f.key}
                  aria-controls="check-fix-panel"
                  disabled={!count}
                  onClick={() => setOpen(open === f.key ? null : f.key)}
                >
                  <ToolArt of={f.key} />
                  <span className="tool-card-text">
                    <span className="tool-card-name">{f.label}</span>
                    <span className="tool-card-about">
                      {count === null
                        ? "Checking…"
                        : count
                          ? plural(count, "book")
                          : "✓ None found"}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>

          {fix && listed.length > 0 && (
            <section
              className="check-panel"
              id="check-fix-panel"
              aria-label={fix.label}
            >
              <p className="muted">{fix.help}</p>
              {fix.key === "authors" ? (
                <AuthorFixes
                  books={listed.flatMap((f) => books.get(f.book_ids[0]) ?? [])}
                  mount={mount}
                  onShow={onShow}
                  onSaved={(ids) =>
                    fixed(`Added an author to ${plural(ids.length, "book")}.`)
                  }
                />
              ) : (
                <>
                  <ul className="check-books">
                    {listed.map((f) => {
                      const repaired = f.repairs
                        ? describeRepairs(f.repairs)
                        : "";
                      return (
                        <li key={`${f.check}:${f.book_ids[0]}`}>
                          <button
                            className="link"
                            onClick={() => onShow(f.book_ids[0])}
                          >
                            {title(f.book_ids[0])}
                          </button>
                          <span className="muted">
                            {repaired
                              ? `${repaired}.`
                              : f.check === "no_cover"
                                ? "No cover"
                                : f.detail}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                  <div className="check-fix">
                    {fix.key === "covers" ? (
                      <button
                        className="primary"
                        onClick={() => onCovers(listed)}
                      >
                        Find better covers…
                      </button>
                    ) : repairable.length > 0 ? (
                      <button
                        className="primary"
                        disabled={repairing}
                        onClick={() => void repair(repairable)}
                      >
                        {repairing
                          ? "Repairing…"
                          : `Repair ${plural(repairable.length, "book")}`}
                      </button>
                    ) : (
                      <span className="muted">
                        Another copy of the book is the only fix.
                      </span>
                    )}
                  </div>
                </>
              )}
            </section>
          )}

          {shown.length > 0 && (
            <div className="check-groups">
              <h3 className="check-others">Other things to know</h3>
              {shown.map((g) => (
                <section key={g.kind} className={g.info.note ? "note" : ""}>
                  <h4>
                    {g.info.label}{" "}
                    <span className="muted">{g.findings.length}</span>
                  </h4>
                  <p className="muted">{g.info.help}</p>
                  <ul>
                    {g.findings.map((f, i) => (
                      <li key={i}>
                        {f.book_ids.length === 1 ? (
                          <button
                            className="link"
                            onClick={() => onShow(f.book_ids[0])}
                          >
                            {title(f.book_ids[0])}
                          </button>
                        ) : null}
                        {f.detail && <span className="muted"> {f.detail}</span>}
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </div>
        <div className="form-actions">
          {notes.length > 0 && (
            <button className="link" onClick={() => setShowNotes((s) => !s)}>
              {showNotes
                ? "Hide notes"
                : `Show ${plural(
                    notes.reduce((n, g) => n + g.findings.length, 0),
                    "note",
                  )}`}
            </button>
          )}
          <ReviewOnAdd />
          <span className="spacer" />
          <button className="secondary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
