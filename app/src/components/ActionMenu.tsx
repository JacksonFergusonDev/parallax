import { DropMenu } from "./DropMenu";

interface Props {
  label: string;
  icon?: React.ReactNode;
  disabled?: boolean;
  items: { label: string; onPick: () => void; disabled?: boolean }[];
}

/** A button that opens a short list of actions. */
export function ActionMenu({ label, icon, disabled, items }: Props) {
  return (
    <DropMenu
      disabled={disabled}
      trigger={
        <>
          {icon}
          <span>
            {label} <span aria-hidden="true">▾</span>
          </span>
        </>
      }
    >
      {(pick) =>
        items.map((item) => (
          <button
            key={item.label}
            disabled={item.disabled}
            role="menuitem"
            tabIndex={-1}
            onClick={pick(item.onPick)}
          >
            {item.label}
          </button>
        ))
      }
    </DropMenu>
  );
}
