import { FolderPlus } from "lucide-react";
import type { Collection } from "../api/bindings";
import { DropMenu } from "./DropMenu";

interface Props {
  collections: Collection[];
  disabled?: boolean;
  label: string;
  onPick: (name: string) => void;
  onNew: () => void;
}

/** A button that opens a list of collections plus "New collection…". */
export function CollectionMenu({
  collections,
  disabled,
  label,
  onPick,
  onNew,
}: Props) {
  return (
    <DropMenu
      disabled={disabled}
      trigger={
        <>
          <FolderPlus />
          <span>
            {label} <span aria-hidden="true">▾</span>
          </span>
        </>
      }
    >
      {(pick) => (
        <>
          {collections.map((c) => (
            <button
              key={c.name}
              role="menuitem"
              tabIndex={-1}
              onClick={pick(() => onPick(c.name))}
            >
              {c.name} <span className="muted">{c.book_count}</span>
            </button>
          ))}
          {collections.length > 0 && <hr />}
          <button role="menuitem" tabIndex={-1} onClick={pick(onNew)}>
            New collection…
          </button>
        </>
      )}
    </DropMenu>
  );
}
