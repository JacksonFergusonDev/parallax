import type { DeviceAddress } from "../api/bindings";
import { useState } from "react";
import type { Book } from "../api/library";
import { GoodreadsView } from "./GoodreadsView";
import { HighlightsView } from "./HighlightsView";
import { ReadingView } from "./ReadingView";

export type ReadingSource = "kobo" | "goodreads" | "highlights";

const KEY = "parallax.readingSource";

/** The source Reading last showed, from this window's storage. */
export function savedReadingSource(): ReadingSource {
  try {
    const saved = localStorage.getItem(KEY);
    return saved === "goodreads" || saved === "highlights" ? saved : "kobo";
  } catch {
    return "kobo";
  }
}

export function saveReadingSource(source: ReadingSource) {
  try {
    localStorage.setItem(KEY, source);
  } catch {
    // Storage can be unavailable; Reading then opens on the Kobo.
  }
}

interface Props {
  /** Reading is the tab on screen. */
  active: boolean;
  source: ReadingSource;
  onSource: (source: ReadingSource) => void;
  /** The connected Kobo; null shows the last saved stats. */
  mount: DeviceAddress | null;
  library: Book[];
  /** Changes when the saved Goodreads books may have. */
  goodreadsStamp: unknown;
  onGoodreadsImport: () => void;
}

/** Reading: your Kobo's own stats, what your Goodreads shelves say, or every
 * passage you've highlighted. */
export function ReadingTab({
  active,
  source,
  onSource,
  mount,
  library,
  goodreadsStamp,
  onGoodreadsImport,
}: Props) {
  // Each source stays mounted once shown, so switching back to it keeps what
  // it loaded and where it was instead of flashing its loading text.
  const [shown, setShown] = useState<Set<ReadingSource>>(
    () => new Set([source]),
  );
  if (!shown.has(source)) setShown(new Set([...shown, source]));
  return (
    <div className="reading-tab">
      <div
        className="segmented reading-switch"
        role="group"
        aria-label="Reading from"
      >
        {(
          [
            ["kobo", "Kobo"],
            ["goodreads", "Goodreads"],
            ["highlights", "Highlights"],
          ] as const
        ).map(([s, label]) => (
          <button
            key={s}
            aria-pressed={source === s}
            className={source === s ? "active" : ""}
            onClick={() => onSource(s)}
          >
            {label}
          </button>
        ))}
      </div>
      {shown.has("kobo") && (
        <div className="reading-source-panel" hidden={source !== "kobo"}>
          <ReadingView
            mount={mount}
            library={library}
            active={active && source === "kobo"}
          />
        </div>
      )}
      {shown.has("goodreads") && (
        <div className="reading-source-panel" hidden={source !== "goodreads"}>
          <GoodreadsView stamp={goodreadsStamp} onImport={onGoodreadsImport} />
        </div>
      )}
      {shown.has("highlights") && (
        <div className="reading-source-panel" hidden={source !== "highlights"}>
          <HighlightsView
            library={library}
            active={active && source === "highlights"}
          />
        </div>
      )}
    </div>
  );
}
