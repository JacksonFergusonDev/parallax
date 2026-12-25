// The book grid and list bodies. Beyond a couple of hundred books only the
// rows near what's on screen are rendered (see useWindowing), so a library of
// thousands stays quick. Smaller ones render exactly as they would without it.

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

interface GridProps<T> {
  items: readonly T[];
  keyOf: (item: T) => Key;
  render: (item: T) => ReactNode;
  /** An item to keep drawn when it's off screen. */
  keep?: Key | null;
}

/** A grid of covers. */
export function BookGrid<T>({ items, keyOf, render, keep }: GridProps<T>) {
  const { windowed, parts, start, onFocus, total } = useWindowing(
    [items],
    keyOf,
    { keep },
  );
  const part = parts.find((p) => p.kind === "section");
  return (
    <div
      className="grid"
      ref={start}
      onFocus={(e) => onFocus(e, 0)}
      {...(windowed && {
        role: "group",
        "aria-label": `${total.toLocaleString()} books`,
        "data-window-section": 0,
        "data-window-rows": "",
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
  keep?: Key | null;
}

/** Covers grouped on series shelves. */
export function BookShelves<T>({
  groups,
  keyOf,
  render,
  keep,
}: ShelvesProps<T>) {
  const { windowed, parts, start, onFocus } = useWindowing(
    groups.map((g) => g.members),
    keyOf,
    { keep, headings: groups.map((g) => g.name ?? "") },
  );
  return (
    <>
      {windowed && <div ref={start} aria-hidden="true" />}
      {parts.map((part) => {
        if (part.kind === "space") return space(part);
        const { name, members } = groups[part.section];
        return (
          <section
            className="series-shelf"
            key={name ?? ""}
            onFocus={(e) => onFocus(e, part.section)}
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
}

interface RowsProps<T> {
  groups: readonly Shelf<T>[];
  keyOf: (item: T) => Key;
  render: (item: T) => ReactNode;
  /** A heading row (`.series-row`) for each group, if they're grouped. */
  heading?: (group: Shelf<T>) => ReactNode;
  keep?: Key | null;
}

/** The body of a list, in one row group or several. */
export function BookRows<T>({
  groups,
  keyOf,
  render,
  heading,
  keep,
}: RowsProps<T>) {
  const { windowed, parts, start, onFocus, total } = useWindowing(
    groups.map((g) => g.members),
    keyOf,
    { keep, headings: heading && groups.map((g) => g.name ?? "") },
  );
  /** A windowed list says how many books it has, as most aren't there. */
  const label = ({ name, members }: Shelf<T>) =>
    heading
      ? `${name ?? "Without a series"}, ${members.length.toLocaleString()} of ${total.toLocaleString()} books`
      : `${total.toLocaleString()} books`;
  return (
    <>
      {windowed && <div ref={start} aria-hidden="true" />}
      {parts.map((part) => {
        if (part.kind === "space") return space(part);
        const group = groups[part.section];
        return (
          <div
            key={group.name ?? ""}
            onFocus={(e) => onFocus(e, part.section)}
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
