import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  applyUpscale,
  cancelDetailedUpscale,
  cancelUpscale,
  onUpscaleProgress,
  previewUpscale,
  upscaleTiles,
  type Book,
  type UpscalePreview,
} from "../api";
import {
  timeLeft,
  UpscaleEstimate,
  type UpscaleStatus,
} from "../upscaleEstimate";

interface Props {
  books: Book[];
  /** Called with the updated book each time an upscaled cover is kept. */
  onChanged: (book: Book) => void;
  onClose: () => void;
  /** Part of a longer review: shows where in it this is. */
  step?: ReactNode;
}

/** The detailed model's go at one cover, running or finished. */
interface Retry {
  id: number;
  preview: UpscalePreview | null;
  /** Whether its result, rather than the fast one, is on screen. */
  showing: boolean;
}

const CREDITS = {
  fast: "Model: realesr-general-x4v3 by Xintao Wang and others, BSD-3-Clause, converted to Core ML.",
  detailed:
    "Model: 4xBHI_dat2_real by Philip Hofmann, CC BY 4.0, converted to Core ML.",
};

/**
 * Upscales covers one at a time and asks about each. The next cover is
 * prepared while the current one is being judged; nothing changes in the
 * library unless "Use upscaled" is pressed. Covers go through the fast model,
 * and any one can be tried again with the detailed one.
 */
export function UpscaleReview({ books, onChanged, onClose, step }: Props) {
  const [ready, setReady] = useState<UpscalePreview[]>([]);
  const [position, setPosition] = useState(0);
  const [finished, setFinished] = useState(false);
  const [fullSize, setFullSize] = useState(0);
  const [kept, setKept] = useState(0);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<UpscaleStatus | null>(null);
  const [workingOn, setWorkingOn] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [retry, setRetry] = useState<Retry | null>(null);
  const [retryStatus, setRetryStatus] = useState<UpscaleStatus | null>(null);
  const [retryError, setRetryError] = useState<string | null>(null);
  const ids = useRef(books.map((b) => b.id));
  /** The retry being waited for. A dropped one no longer matches. */
  const retrying = useRef<{ id: number; estimate: UpscaleEstimate } | null>(
    null,
  );

  useEffect(() => {
    let alive = true;
    let estimate: UpscaleEstimate | null = null;
    const unlisten = onUpscaleProgress((p) => {
      if (!alive) return;
      if (p.detailed) {
        const job = retrying.current;
        if (job?.id === p.id)
          setRetryStatus(job.estimate.record(p, performance.now()));
        return;
      }
      if (!estimate) return;
      setStatus(estimate.record(p, performance.now()));
      setWorkingOn(p.id);
    });
    (async () => {
      try {
        estimate = new UpscaleEstimate(await upscaleTiles(ids.current));
      } catch (e) {
        if (alive) setError(String(e));
        return;
      }
      for (const id of ids.current) {
        if (!alive) return;
        try {
          const preview = await previewUpscale(id);
          if (!alive) return;
          if (preview) setReady((r) => [...r, preview]);
          else setFullSize((n) => n + 1);
        } catch (e) {
          if (alive) setError(String(e));
          return;
        }
      }
      if (alive) setFinished(true);
    })();
    return () => {
      alive = false;
      unlisten.then((f) => f());
      void cancelUpscale();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const current = ready.at(position);
  const book = books.find((b) => b.id === current?.id);
  const done = finished && position >= ready.length;

  // A single cover has nothing to sum up: deciding on it is the end.
  useEffect(() => {
    if (done && books.length === 1) onClose();
  }, [done, books.length, onClose]);

  const retried = retry && retry.id === current?.id ? retry : null;
  // Keep the fast preview's `before` URL so toggling models only swaps `after`.
  const shown =
    retried?.showing && retried.preview && current
      ? { ...retried.preview, before: current.before }
      : current;

  const dropRetry = useCallback(() => {
    if (retrying.current) void cancelDetailedUpscale();
    retrying.current = null;
    setRetry(null);
    setRetryError(null);
  }, []);

  const tryDetailed = useCallback(async () => {
    if (!current) return;
    const { id } = current;
    const job = { id, estimate: new UpscaleEstimate(0) };
    retrying.current = job;
    setRetry({ id, preview: null, showing: false });
    setRetryStatus(null);
    setRetryError(null);
    try {
      const preview = await previewUpscale(id, true);
      if (retrying.current !== job) return;
      retrying.current = null;
      setRetry(preview && { id, preview, showing: true });
    } catch (e) {
      if (retrying.current !== job) return;
      retrying.current = null;
      setRetry(null);
      setRetryError(String(e));
    }
  }, [current]);

  const next = useCallback(() => {
    dropRetry();
    setPosition((p) => p + 1);
  }, [dropRetry]);

  const keep = useCallback(async () => {
    if (!shown) return;
    if (retrying.current) dropRetry();
    setSaving(true);
    setError(null);
    try {
      onChanged(await applyUpscale(shown.id, shown.run));
      setKept((n) => n + 1);
      next();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }, [shown, onChanged, next, dropRetry]);

  const running = !finished && !error;
  const title = books.find((b) => b.id === workingOn)?.title;
  const working = !running
    ? ""
    : status
      ? `Upscaling ${title ?? "cover"}`
      : "Starting…";
  const left = status ? timeLeft(status.secondsLeft) : "";

  return (
    <div className="modal-backdrop">
      <div
        className={`modal upscale-review ${step ? "review-large" : ""}`}
        role="dialog"
        aria-label="Upscale covers"
      >
        {step}
        <div className="modal-head">
          <div>
            <h2>Upscale {books.length === 1 ? "cover" : "covers"}</h2>
            <p className="muted">
              {current && book
                ? books.length === 1
                  ? book.title
                  : `${book.title} · ${position + 1} of ${books.length - fullSize}`
                : working}
            </p>
          </div>
          <button className="icon" aria-label="Close" onClick={onClose}>
            ×
          </button>
        </div>
        {error && <p className="notice notice-error">{error}</p>}
        {retryError && <p className="notice notice-error">{retryError}</p>}
        {current && shown ? (
          // Keyed by the cover, not the result, so switching models keeps
          // the divider and zoom where they are.
          <Compare key={`${current.id}-${current.run}`} preview={shown} />
        ) : done ? (
          <p className="muted modal-empty">
            {kept === 1 ? "1 cover" : `${kept} covers`} upscaled.
          </p>
        ) : (
          !error && (
            <div className="modal-empty upscale-waiting">
              <UpscaleBar status={status} />
              <span className="muted">{left || "\u00a0"}</span>
            </div>
          )
        )}
        {current && (
          <ModelChoice
            retry={retried}
            status={retryStatus}
            disabled={saving}
            onTry={tryDetailed}
            onStop={dropRetry}
            onShow={(showing) => setRetry((r) => r && { ...r, showing })}
          />
        )}
        <div className="form-actions">
          <span className="muted upscale-credit">
            {current && running ? (
              <>
                <UpscaleBar status={status} />
                {[working, left].filter(Boolean).join(" · ")}
              </>
            ) : (
              CREDITS[retried?.showing ? "detailed" : "fast"]
            )}
          </span>
          {current ? (
            <>
              <button disabled={saving} onClick={next}>
                Keep original
              </button>
              <button className="primary" disabled={saving} onClick={keep}>
                Use upscaled
              </button>
            </>
          ) : (
            <button className={done ? "primary" : ""} onClick={onClose}>
              {done ? "Done" : "Cancel"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

/** Offers the detailed model for the cover on screen, and switches between
 * the two results once it has run. */
function ModelChoice({
  retry,
  status,
  disabled,
  onTry,
  onStop,
  onShow,
}: {
  retry: Retry | null;
  status: UpscaleStatus | null;
  disabled: boolean;
  onTry: () => void;
  onStop: () => void;
  onShow: (detailed: boolean) => void;
}) {
  if (!retry)
    return (
      <div className="upscale-model">
        <button disabled={disabled} onClick={onTry}>
          Try detailed model
        </button>
        <span className="muted">
          Slower, and can keep more fine detail in this cover.
        </span>
      </div>
    );
  if (!retry.preview)
    return (
      <div className="upscale-model">
        <button disabled={disabled} onClick={onStop}>
          Stop
        </button>
        <UpscaleBar status={status} />
        <span className="muted">
          Running the detailed model · {timeLeft(status?.secondsLeft ?? null)}
        </span>
      </div>
    );
  return (
    <div className="upscale-model">
      <div className="segmented" role="group" aria-label="Model">
        {[false, true].map((detailed) => (
          <button
            key={String(detailed)}
            className={retry.showing === detailed ? "active" : ""}
            aria-pressed={retry.showing === detailed}
            disabled={disabled}
            onClick={() => onShow(detailed)}
          >
            {detailed ? "Detailed" : "Fast"}
          </button>
        ))}
      </div>
      <span className="muted">Use upscaled keeps the one you see.</span>
    </div>
  );
}

/**
 * Glides towards the end of the running tile rather than stepping when one
 * finishes, with a pulse travelling through it. Before the first tile, while
 * the model loads, only the pulse shows.
 */
function UpscaleBar({ status }: { status: UpscaleStatus | null }) {
  const percent = status ? status.target * 100 : 0;
  return (
    <div
      className={`upscale-bar ${status ? "" : "starting"}`}
      role="progressbar"
      aria-label="Upscaling progress"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={status ? Math.round(percent) : undefined}
    >
      <div
        className="upscale-bar-fill"
        style={{
          width: `${percent}%`,
          // A little slow, so the next tile lands before the bar stops.
          transitionDuration: `${(status?.tileMs ?? 0) * 1.2}ms`,
        }}
      />
    </div>
  );
}

/** Before and after stacked, with a divider to drag between them. */
function Compare({ preview }: { preview: UpscalePreview }) {
  const [split, setSplit] = useState(50);
  const [actualSize, setActualSize] = useState(false);
  const [beforeW, beforeH] = preview.before_size;
  const [afterW, afterH] = preview.after_size;
  return (
    <div className="upscale-compare">
      <div className={`compare-stage ${actualSize ? "actual-size" : ""}`}>
        <div
          className="compare-images"
          style={{
            aspectRatio: `${afterW} / ${afterH}`,
            width: actualSize ? `${afterW}px` : undefined,
          }}
        >
          <img src={convertFileSrc(preview.before)} alt="Before" />
          <img
            src={convertFileSrc(preview.after)}
            alt="After"
            style={{ clipPath: `inset(0 0 0 ${split}%)` }}
          />
          <span className="compare-divider" style={{ left: `${split}%` }} />
        </div>
      </div>
      <div className="compare-controls">
        <span className="muted">
          Before {beforeW} × {beforeH}
        </span>
        <input
          type="range"
          min={0}
          max={100}
          value={split}
          aria-label="Compare before and after"
          onChange={(e) => setSplit(Number(e.target.value))}
        />
        <span className="muted">
          After {afterW} × {afterH}
        </span>
        <button className="link" onClick={() => setActualSize((a) => !a)}>
          {actualSize ? "Fit" : "Actual size"}
        </button>
      </div>
      <p className="muted compare-hint">
        Little difference is normal at this size. Unless lettering or faces look
        worse at <strong>Actual size</strong>, use the upscaled cover.
      </p>
    </div>
  );
}
