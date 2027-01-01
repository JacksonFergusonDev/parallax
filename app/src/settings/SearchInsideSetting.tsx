import { useEffect, useState } from "react";
import type { SearchInfo } from "../api/bindings";
import { searchInfo, setSearchInside } from "../api/search";
import { formatBytes } from "../formatBytes";

/** The switch for searching inside books, and the room its index takes. */
export function SearchInsideSetting({ value }: { value?: string | null }) {
  const [info, setInfo] = useState<SearchInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    searchInfo().then(
      (next) => alive && setInfo(next),
      (e) => alive && setError(String(e)),
    );
    return () => {
      alive = false;
    };
  }, [value]);

  const turn = (on: boolean) => {
    setBusy(true);
    setError(null);
    setSearchInside(on)
      .then(setInfo, (e) => setError(String(e)))
      .finally(() => setBusy(false));
  };

  return (
    <div className="settings-check">
      <label>
        <input
          type="checkbox"
          checked={info?.enabled ?? false}
          disabled={!info || busy}
          onChange={(e) => turn(e.target.checked)}
        />
        Search inside books
      </label>
      {info && (
        <p className="hint">
          {info.enabled
            ? `The index takes ${info.index_bytes ? formatBytes(info.index_bytes) : "nothing"} now, and about ${formatBytes(info.estimate_bytes)} once every book is read. Turning this off deletes it.`
            : `Find a line you remember in any book. It keeps an index of their words, about ${formatBytes(info.estimate_bytes)} for your library.`}
        </p>
      )}
      {error && (
        <p className="notice notice-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
