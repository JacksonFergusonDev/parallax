import { useEffect, useRef, useState } from "react";
import { Dialog } from "./Dialog";

interface Props {
  title: string;
  initial?: string;
  confirmLabel: string;
  onSubmit: (name: string) => Promise<void>;
  onClose: () => void;
}

/** A small modal asking for a name (new or renamed collection). */
export function NameDialog({
  title,
  initial = "",
  confirmLabel,
  onSubmit,
  onClose,
}: Props) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.select();
  }, []);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await onSubmit(name.trim());
      onClose();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog label={title} className="small" onClose={onClose} onSubmit={submit}>
      <h2>{title}</h2>
      <input
        ref={input}
        aria-label="Name"
        value={name}
        onChange={(e) => setName(e.target.value)}
        autoFocus
      />
      {error && (
        <p className="notice notice-error" role="alert">
          {error}
        </p>
      )}
      <div className="form-actions">
        <button type="button" className="secondary" onClick={onClose}>
          Cancel
        </button>
        <button
          type="submit"
          className="primary"
          disabled={busy || !name.trim()}
        >
          {confirmLabel}
        </button>
      </div>
    </Dialog>
  );
}
