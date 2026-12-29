// The book grid and list bodies. In a library or device of more than a couple
// of hundred books only the rows near what's on screen are rendered (see
// useWindowing), so thousands stay quick. All sizes share one roving Tab stop
// with arrow, Home and End movement between books.

import { type Key, type ReactNode } from "react";
import { useWindowing } from "../useWindowing";
import type { RowPart } from "../windowing";

function space(part: { key: string; height: number }, inGrid = false) {
  return (
    <div
      key={part.key}
      aria-hidden="true"
      data-window-space=""
      style={{ height: part.height, ...(inGrid && { gridColumn: "1 / -1" }) }}
    />
  );
}

function rows<T>(
  parts: RowPart[],
  items: readonly T[],
  render: (item: T) => ReactNode,
  inGrid = false,
) {
  return parts.flatMap<ReactNode>((part) =>
    part.kind === "space"
      ? [space(part, inGrid)]
      : items.slice(part.from, part.to).map(render),
  );
}

const bookCount = (n: number) =>
  `${n.toLocaleString()} ${n === 1 ? "book" : "books"}`;

interface GridProps<T> {
  items: readonly T[];
  keyOf: (item: T) => Key;
  /** How many books there are before searching and filtering. */
  size: number;
  render: (item: T) => ReactNode;
  /** An item to keep drawn when it's off screen. */
  keep?: Key | null;
  /** Extends or shrinks selection when Shift+Arrow/Home/End moves focus. */
  onShiftSelect?: (from: T, to: T) => void;
  /** Called when plain Arrow/Home/End moves focus without Shift. */
  onNavigate?: (to: T) => void;
}

/** A grid of covers. */
export function BookGrid<T>({
  items,
  keyOf,
  render,
  size,
  keep,
  onShiftSelect,
  onNavigate,
}: GridProps<T>) {
  const { windowed, parts, start, onFocus, onKeyDown, total } = useWindowing(
    [items],
    keyOf,
    { size, keep, navigation: "grid", onShiftSelect, onNavigate },
  );
  const part = parts.find((p) => p.kind === "section");
  return (
    <div
      className="grid"
      ref={start}
      onFocus={(e) => onFocus(e, 0)}
      onKeyDown={(e) => onKeyDown(e, 0)}
      data-window-section={0}
      data-window-rows=""
      {...(windowed && {
        role: "group",
        "aria-label": bookCount(total),
      })}
    >
      {part
        ? rows(part.rows, items, render, true)
        : parts.map((p) => p.kind === "space" && space(p, true))}
    </div>
  );
}

export interface Shelf<T> {
  name: string | null;
  members: readonly T[];
}

interface ShelvesProps<T> {
  groups: readonly Shelf<T>[];
  keyOf: (item: T) => Key;
  render: (item: T) => ReactNode;
  size: number;
  keep?: Key | null;
  onShiftSelect?: (from: T, to: T) => void;
  onNavigate?: (to: T) => void;
}

/** Covers grouped on series shelves. */
export function BookShelves<T>({
  groups,
  keyOf,
  render,
  size,
  keep,
  onShiftSelect,
  onNavigate,
}: ShelvesProps<T>) {
  const { parts, start, onFocus, onKeyDown } = useWindowing(
    groups.map((g) => g.members),
    keyOf,
    {
      size,
      keep,
      headings: groups.map((g) => g.name ?? ""),
      navigation: "grid",
      onShiftSelect,
      onNavigate,
    },
  );
  return (
    <>
      <div ref={start} aria-hidden="true" />
      {parts.map((part) => {
        if (part.kind === "space") return space(part);
        const { name, members } = groups[part.section];
        return (
          <section
            className="series-shelf"
            key={name ?? ""}
            onFocus={(e) => onFocus(e, part.section)}
            onKeyDown={(e) => onKeyDown(e, part.section)}
            data-window-section={part.section}
            data-window-shelf=""
          >
            <h2 data-window-header="">
              {name ?? "Without a series"}{" "}
              <span className="muted">· {members.length}</span>
            </h2>
            <div className="grid" data-window-rows="">
              {rows(part.rows, members, render, true)}
            </div>
          </section>
        );
      })}
    </>
  );
}

interface RowsProps<T> {
  groups: readonly Shelf<T>[];
  keyOf: (item: T) => Key;
  render: (item: T) => ReactNode;
  /** A heading row (`.series-row`) for each group, if they're grouped. */
  heading?: (group: Shelf<T>) => ReactNode;
  size: number;
  keep?: Key | null;
  onShiftSelect?: (from: T, to: T) => void;
  onNavigate?: (to: T) => void;
}

/** The body of a list, in one row group or several. */
export function BookRows<T>({
  groups,
  keyOf,
  render,
  heading,
  size,
  keep,
  onShiftSelect,
  onNavigate,
}: RowsProps<T>) {
  const { windowed, parts, start, onFocus, onKeyDown, total } = useWindowing(
    groups.map((g) => g.members),
    keyOf,
    {
      size,
      keep,
      headings: heading && groups.map((g) => g.name ?? ""),
      navigation: "list",
      onShiftSelect,
      onNavigate,
    },
  );
  /** A windowed list says how many books it has, as most aren't there. */
  const label = ({ name, members }: Shelf<T>) =>
    heading
      ? `${name ?? "Without a series"}, ${members.length.toLocaleString()} of ${bookCount(total)}`
      : bookCount(total);
  return (
    <>
      <div ref={start} aria-hidden="true" />
      {parts.map((part) => {
        if (part.kind === "space") return space(part);
        const group = groups[part.section];
        return (
          <div
            key={group.name ?? ""}
            onFocus={(e) => onFocus(e, part.section)}
            onKeyDown={(e) => onKeyDown(e, part.section)}
            {...(windowed && { role: "group", "aria-label": label(group) })}
            data-window-section={part.section}
            data-window-rows=""
          >
            {heading?.(group)}
            {rows(part.rows, group.members, render)}
          </div>
        );
      })}
    </>
  );
}
