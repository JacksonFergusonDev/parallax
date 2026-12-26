import { useEffect, useId, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  highlightsExport,
  type HighlightFormat,
  type HighlightsExported,
} from "../api";

interface Props {
  /** The highlights on show, when filters hide some; otherwise null. */
  shown: string[] | null;
  /** How many books those highlights are in. */
  shownBooks: number;
  total: number;
  onClose: () => void;
}

const FORMATS: [HighlightFormat, string, string][] = [
  [
    "folder",
    "A folder with a file for each book",
    "Markdown with book details at the top, for Obsidian and similar apps.",
  ],
  ["markdown", "One Markdown file", "Every book under its own heading."],
  ["csv", "Spreadsheet (CSV)", "A row for each highlight."],
  ["json", "JSON", "Every detail, for other tools."],
];

const EXTENSION = { markdown: "md", json: "json", csv: "csv" };

const count = (n: number) => `${n} ${n === 1 ? "highlight" : "highlights"}`;

/** What happened, in a sentence or two, and the files left alone. */
function Done({ done, path }: { done: HighlightsExported; path: string }) {
  const folder = done.folder;
  if (done.highlights === 0)
    return (
      <p className="notice notice-info wrap highlight-done" role="status">
        No highlights found, so nothing was written.
      </p>
    );
  return (
    <div className="notice notice-info wrap highlight-done" role="status">
      <p>
        Saved {count(done.highlights)} from {done.books}{" "}
        {done.books === 1 ? "book" : "books"} to {path}
      </p>
      {folder && (
        <p>
          {folder.created.length} new, {folder.updated.length} updated,{" "}
          {folder.unchanged.length} already up to date.
        </p>
      )}
      {folder && folder.kept.length > 0 && (
        <>
          <p>
            These files were yours or had your changes, so they're as before:
          </p>
          <ul>
            {folder.kept.map((k) => (
              <li key={k.written_as}>
                {k.file} (the new export is {k.written_as})
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

/** Chooses what to export and how, then where. */
export function HighlightsExport({ shown, shownBooks, total, onClose }: Props) {
  const [format, setFormat] = useState<HighlightFormat>("folder");
  const [everything, setEverything] = useState(shown === null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<{
    result: HighlightsExported;
    path: string;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setDone(null);
    setBusy(true);
    try {
      const path =
        format === "folder"
          ? await open({ directory: true, title: "Export highlights to" })
          : await save({
              defaultPath: `Highlights.${EXTENSION[format]}`,
              filters: [
                {
                  name: format.toUpperCase(),
                  extensions: [EXTENSION[format]],
                },
              ],
            });
      if (typeof path !== "string") return;
      const result = await highlightsExport(
        format,
        path,
        everything ? null : shown,
      );
      setDone({ result, path });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <form
        className="modal export"
        onSubmit={submit}
        onClick={(e) => e.stopPropagation()}
        aria-labelledby={titleId}
      >
        <h2 id={titleId}>Export highlights</h2>
        {shown && (
          <fieldset className="highlight-choices">
            <legend className="export-label">What to export</legend>
            <label className="export-check">
              <input
                type="radio"
                name="scope"
                checked={!everything}
                onChange={() => setEverything(false)}
              />
              {format === "folder"
                ? `The ${shownBooks === 1 ? "book" : `${shownBooks} books`} you're showing, with all ${shownBooks === 1 ? "its" : "their"} highlights`
                : `What you're showing (${count(shown.length)})`}
            </label>
            <label className="export-check">
              <input
                type="radio"
                name="scope"
                checked={everything}
                onChange={() => setEverything(true)}
              />
              Everything ({count(total)})
            </label>
          </fieldset>
        )}
        <fieldset className="highlight-choices">
          <legend className="export-label">Save as</legend>
          {FORMATS.map(([value, label, hint]) => (
            <label key={value} className="export-check">
              <input
                type="radio"
                name="format"
                checked={format === value}
                onChange={() => setFormat(value)}
              />
              <span>
                {label}
                <span className="hint highlight-format-hint">{hint}</span>
              </span>
            </label>
          ))}
        </fieldset>
        {format === "folder" && (
          <p className="hint">
            Export to the same folder again to bring it up to date. Files you've
            changed are never overwritten: the new export goes beside them. Each
            file holds all of its book's highlights.
          </p>
        )}
        {done && <Done done={done.result} path={done.path} />}
        {error && <p className="notice notice-error wrap">{error}</p>}
        <div className="form-actions">
          <button type="button" className="secondary" onClick={onClose}>
            {done ? "Done" : "Cancel"}
          </button>
          <button type="submit" className="primary" disabled={busy}>
            {format === "folder" ? "Choose folder…" : "Save…"}
          </button>
        </div>
      </form>
    </div>
  );
}
