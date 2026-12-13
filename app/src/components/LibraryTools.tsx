import { useEffect, useRef } from "react";
import { ToolArt, type ToolDrawing } from "./ToolArt";

export interface LibraryTool {
  name: string;
  about: string;
  art: ToolDrawing;
  /** Which books it acts on, when that depends on what's selected. */
  scope?: string;
  disabled?: boolean;
  onPick: () => void;
}

export interface ToolGroup {
  name: string;
  tools: LibraryTool[];
}

interface Props {
  title?: string;
  featured: LibraryTool;
  groups: ToolGroup[];
  onClose: () => void;
}

/** Every tool in a section, with what it does. Picking one opens its window. */
export function LibraryTools({
  title = "Library tools",
  featured,
  groups,
  onClose,
}: Props) {
  const dialog = useRef<HTMLDivElement>(null);

  useEffect(() => {
    dialog.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const card = (tool: LibraryTool, wide = false) => (
    <button
      key={tool.name}
      className={wide ? "tool-card wide" : "tool-card"}
      disabled={tool.disabled}
      onClick={() => {
        onClose();
        tool.onPick();
      }}
    >
      <ToolArt of={tool.art} />
      <span className="tool-card-text">
        <span className="tool-card-name">{tool.name}</span>
        <span className="tool-card-about">{tool.about}</span>
        {tool.scope && <span className="tool-card-scope">{tool.scope}</span>}
      </span>
    </button>
  );

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal library-tools"
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        ref={dialog}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h2>{title}</h2>
          <button className="icon" aria-label="Close" onClick={onClose}>
            ×
          </button>
        </div>
        {card(featured, true)}
        {groups.map((group) => (
          <section key={group.name} aria-label={group.name}>
            <h3>{group.name}</h3>
            <div
              className={
                group.tools.length === 4 ? "tool-grid two" : "tool-grid"
              }
            >
              {group.tools.map((tool) => card(tool))}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}
