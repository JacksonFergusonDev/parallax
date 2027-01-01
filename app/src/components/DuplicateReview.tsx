import { GeneratedCover } from "./GeneratedCover";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type { BookId, ContentId, DuplicateReason } from "../api/bindings";
import { useBookProgress, type PrepareRemoval } from "../bookProgress";
import { useWindowing } from "../useWindowing";
import { BookProgressBar } from "./BookProgressBar";
import { Dialog } from "./Dialog";

/** A library's copies go by their book, a device's by what it calls them. */
export type ReviewId = BookId | ContentId;

const memberId = (m: ReviewMember<ReviewId>) => String(m.id);

/** One copy in a group, already described for display. */
export interface ReviewMember<Id extends ReviewId> {
  id: Id;
  title: string;
  subtitle: string;
  cover: string | null;
  /** Short facts shown under the title: format, size, progress… */
  facts: string[];
  /** Why this copy can't be removed here, if it can't. */
  locked?: string;
  /** Suggested for removal. */
  remove: boolean;
}

export interface ReviewGroup<Id extends ReviewId> {
  key: string;
  reasons: DuplicateReason[];
  members: ReviewMember<Id>[];
}

interface Props<Id extends ReviewId> {
  /** "library" or "Kobo", for wording. */
  place: string;
  /** Started when the review opens, so later list refreshes don't reshuffle it. */
  groups: Promise<ReviewGroup<Id>[]>;
  prepareRemove: PrepareRemoval<Id>;
  dismiss: (key: string) => Promise<void>;
  onChanged: () => void;
  onClose: () => void;
  /** Part of a longer review: shows where in it this is. */
  step?: ReactNode;
}

const REASONS: Record<DuplicateReason, string> = {
  same_file: "Identical file",
  same_isbn: "Same ISBN",
  same_title_and_author: "Same title and author",
};

/** Walks through probable duplicates one group at a time. */
export function DuplicateReview<Id extends ReviewId>({
  place,
  groups: pending,
  prepareRemove,
  dismiss,
  onChanged,
  onClose,
  step,
}: Props<Id>) {
  const [groups, setGroups] = useState<ReviewGroup<Id>[] | null>(null);
  const [index, setIndex] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [operation, runBookOperation] = useBookProgress();

  useEffect(() => {
    let alive = true;
    pending
      .then((g) => alive && setGroups(g))
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [pending]);

  const group = groups?.[index];
  const close = () => {
    if (index > 0) onChanged();
    onClose();
  };

  return (
    <Dialog
      label={`Duplicates in your ${place}`}
      className={`duplicates ${step ? "review-large" : ""}`}
      onClose={step || operation ? null : close}
    >
      {step}
      <div className="modal-head">
        <div>
          <h2>Duplicates in your {place}</h2>
          <p className="muted">
            {groups === null
              ? "Looking for duplicates…"
              : groups.length === 0
                ? "No duplicates found."
                : group
                  ? `Group ${index + 1} of ${groups.length} · ${group.reasons.map((r) => REASONS[r]).join(" · ")}`
                  : `Reviewed all ${groups.length} ${groups.length === 1 ? "group" : "groups"}.`}
          </p>
        </div>
      </div>
      {operation && <BookProgressBar operation={operation} />}
      {error && (
        <p className="notice notice-error" role="alert">
          {error}
        </p>
      )}
      {group ? (
        <GroupReview
          key={group.key}
          group={group}
          onRemove={async (ids) => {
            const removal = await prepareRemove(ids);
            if (!removal) return;
            await runBookOperation("Removing", removal.run, removal.starting);
            setIndex((i) => i + 1);
          }}
          onDismiss={async () => {
            await dismiss(group.key);
            setIndex((i) => i + 1);
          }}
          onSkip={() => setIndex((i) => i + 1)}
          onError={setError}
        />
      ) : (
        <div className="form-actions">
          <button className="primary" onClick={close} autoFocus>
            {step ? "Next" : "Done"}
          </button>
        </div>
      )}
    </Dialog>
  );
}

function GroupReview<Id extends ReviewId>({
  group,
  onRemove,
  onDismiss,
  onSkip,
  onError,
}: {
  group: ReviewGroup<Id>;
  onRemove: (ids: Id[]) => Promise<void>;
  onDismiss: () => Promise<void>;
  onSkip: () => void;
  onError: (e: string | null) => void;
}) {
  const [chosen, setChosen] = useState<Set<Id>>(
    () =>
      new Set(
        group.members.filter((m) => m.remove && !m.locked).map((m) => m.id),
      ),
  );
  const [busy, setBusy] = useState(false);
  const [changed, setChanged] = useState(false);
  const sections = useMemo(() => [group.members], [group.members]);
  const { windowed, parts, start, onFocus } = useWindowing(sections, memberId, {
    size: group.members.length,
    scrollerSelector: ".duplicate-cards",
    itemSelector: "[data-window-item]",
  });
  const sectionPart = parts.find((p) => p.kind === "section");
  // At least one copy always stays.
  const keepsOne = chosen.size < group.members.length;

  const toggle = (id: Id) => {
    setChanged(true);
    setChosen((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const act = async (f: () => Promise<void>) => {
    setBusy(true);
    onError(null);
    try {
      await f();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <ul
        className="duplicate-cards"
        ref={start}
        onFocus={(e) => onFocus(e, 0)}
        data-window-section={0}
        data-window-rows=""
        aria-label={
          windowed
            ? `${group.members.length.toLocaleString()} copies`
            : undefined
        }
        data-hold-escape={changed || busy ? "" : undefined}
      >
        {(sectionPart?.rows ?? []).flatMap((part) => {
          if (part.kind === "space") {
            return [
              <li
                key={part.key}
                aria-hidden="true"
                data-window-space=""
                className="window-space"
                style={{ height: part.height, gridColumn: "1 / -1" }}
              />,
            ];
          }
          return group.members.slice(part.from, part.to).map((m, idx) => {
            const removing = chosen.has(m.id);
            return (
              <li
                key={m.id}
                data-window-item=""
                aria-setsize={windowed ? group.members.length : undefined}
                aria-posinset={windowed ? part.from + idx + 1 : undefined}
                className={removing ? "removing" : ""}
              >
                <div className="cover">
                  {m.cover ? (
                    <img src={m.cover} alt="" draggable={false} />
                  ) : (
                    <GeneratedCover title={m.title} />
                  )}
                </div>
                <div className="card-title" title={m.title}>
                  {m.title}
                </div>
                <div className="card-author">{m.subtitle}</div>
                <ul className="duplicate-facts">
                  {m.facts.map((f) => (
                    <li key={f}>{f}</li>
                  ))}
                </ul>
                {m.locked ? (
                  <p className="muted duplicate-locked">{m.locked}</p>
                ) : (
                  <label className="duplicate-choice">
                    <input
                      type="checkbox"
                      checked={removing}
                      onChange={() => toggle(m.id)}
                      disabled={busy}
                    />
                    Remove this copy
                  </label>
                )}
              </li>
            );
          });
        })}
      </ul>
      {!keepsOne && (
        <p className="notice notice-error" role="alert">
          Keep at least one copy.
        </p>
      )}
      <div className="form-actions">
        <button
          className="link"
          onClick={() => act(onDismiss)}
          disabled={busy}
          title="Don't show these books together again"
        >
          Not duplicates
        </button>
        <span className="spacer" />
        <button className="secondary" onClick={onSkip} disabled={busy}>
          Skip
        </button>
        <button
          className="primary danger-fill"
          onClick={() => void act(() => onRemove([...chosen]))}
          disabled={busy || chosen.size === 0 || !keepsOne}
        >
          {busy
            ? "Removing…"
            : chosen.size
              ? `Remove ${chosen.size}`
              : "Remove"}
        </button>
      </div>
    </>
  );
}
