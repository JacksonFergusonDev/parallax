import { createPortal } from "react-dom";
import {
  BookmarkCheck,
  Eject,
  FolderMinus,
  Info,
  LibraryBig,
  SlidersHorizontal,
  Trash2,
  Type,
} from "lucide-react";
import {
  colorColumn,
  generatedColor,
  useCoverColors,
  useSettledSort,
} from "../coverColor";
import { ShelfArt } from "./ShelfArt";
import { GeneratedCover } from "./GeneratedCover";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import type {
  Collection,
  CollectionChange,
  DeviceBook,
  DeviceInfo,
  RemoveOutcome,
  SendOutcome,
} from "../api/bindings";
import { changeCollections, listCollections } from "../api/collections";
import { deviceCoverPath, deviceCoverSrc } from "../api/covers";
import { deviceBooks, ejectDevice, tidyDevice } from "../api/devices";
import type { ReportBookProgress } from "../api/ipc";
import type { Book } from "../api/library";
import { setReadingLayout, setReadingStatus } from "../api/reading";
import {
  KOBO_LAYOUT_PARTS,
  getSetting,
  onSettingChange,
} from "../api/settings";
import { importFromDevice } from "../api/transfers";
import { deviceDuplicates, dismissDuplicates } from "../api/upkeep";
import {
  brand,
  deviceColumns,
  filterDeviceBooks,
  shortDate,
  statusLabel,
  summarize,
  summarizeDeviceImport,
  type DeviceKey,
} from "../device";
import { applySort } from "../sort";
import { deviceStateLabel } from "../library";
import { clickSelect, selectionHint } from "../selection";
import { deviceReviewGroups } from "../duplicates";
import { AboutKobo } from "./AboutKobo";
import { AboutKindle } from "./AboutKindle";
import { ActionMenu } from "./ActionMenu";
import { KoboCheck } from "./KoboCheck";
import { LibraryTools, type ToolGroup } from "./LibraryTools";
import { DuplicateReview, type ReviewGroup } from "./DuplicateReview";
import { EnhanceReview } from "./EnhanceReview";
import { CollectionMenu } from "./CollectionMenu";
import { DeviceCard } from "./DeviceCard";
import { BookGrid, BookRows } from "./BookWindow";
import { only } from "../selection";
import { FolderImport } from "./FolderImport";
import { BookProgressBar } from "./BookProgressBar";
import { useBookProgress, type PrepareRemoval } from "../bookProgress";
import { sortCommands, useMenuCommands } from "../menu";
import { useAnnounce } from "../a11y/announce";
import { NameDialog } from "./NameDialog";
import { RulesDialog } from "./RulesDialog";
import {
  SortHeader,
  ViewControls,
  listTracks,
  useViewState,
} from "./ViewControls";

const DEVICE_KEYS = [...deviceColumns.map((c) => c.key), "color" as const];

interface Props {
  device: DeviceInfo;
  /** Increment after app operations that can change device metadata or covers. */
  revision: number;
  query: string;
  /** Library books by device ContentID, for covers. */
  libraryByContentId: Map<string, Book>;
  koboChanges: ReadonlyMap<number, "updated" | "removed">;
  onRemove: (
    ids: string[],
    report?: ReportBookProgress,
  ) => Promise<RemoveOutcome[]>;
  onUpdate: (ids: number[]) => Promise<SendOutcome[]>;
  onChanged: () => void;
  /** Books were added to the library. */
  onLibraryChanged: () => void;
  /** These books are new to the library, and aren't being organised. */
  onBooksAdded: (ids: number[]) => void;
  onEjected: () => void;
  /** About this Kobo is open; the top bar's device badge opens it too. */
  about: boolean;
  onAboutChange: (open: boolean) => void;
  /** Opens Revert changes for this Kobo. */
  onRevert: () => void;
  /** This is the view on screen, so View menu commands are its own. */
  active: boolean;
  /** Brings this view on screen, for a Kobo menu command. */
  onShow: () => void;
}

type Dialog =
  | { kind: "new"; addSelected: boolean }
  | { kind: "rename"; name: string }
  | { kind: "folders" }
  | { kind: "rules" }
  | { kind: "check" }
  | { kind: "duplicates"; groups: Promise<ReviewGroup[]> }
  /** Library ids of this Kobo's books, being enhanced. */
  | { kind: "enhance"; ids: number[] }
  | null;

/** Collections named on the books themselves, with counts. */
function collectionsOf(books: DeviceBook[]): Collection[] {
  const counts = new Map<string, number>();
  for (const b of books)
    for (const name of b.collections)
      counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts]
    .map(([name, book_count]) => ({ name, book_count }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** Whether Settings › Kobo has a reading layout to set on books. */
function useHasLayout() {
  const [parts, setParts] = useState<Set<string>>(new Set());
  useEffect(() => {
    let alive = true;
    void Promise.all(
      KOBO_LAYOUT_PARTS.map((key) =>
        getSetting(key)
          .then((value) => (value ? key : null))
          .catch(() => null),
      ),
    ).then((keys) => {
      if (alive) setParts(new Set(keys.filter((k) => k !== null)));
    });
    const stop = onSettingChange(({ key, value }) => {
      if (!(KOBO_LAYOUT_PARTS as readonly string[]).includes(key)) return;
      setParts((old) => {
        const next = new Set(old);
        if (value) next.add(key);
        else next.delete(key);
        return next;
      });
    });
    return () => {
      alive = false;
      void stop.then((f) => f());
    };
  }, []);
  return parts.size > 0;
}

const deviceBookId = (b: DeviceBook) => b.id;

export function DeviceView({
  device,
  revision,
  query,
  libraryByContentId,
  koboChanges,
  onRemove,
  onUpdate,
  onChanged,
  onLibraryChanged,
  onBooksAdded,
  onEjected,
  onRevert,
  about,
  onAboutChange,
  active,
  onShow,
}: Props) {
  const [books, setBooks] = useState<DeviceBook[] | null>(null);
  const [collections, setCollections] = useState<Collection[]>([]);
  const [shelf, setShelf] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState<"working" | "ejecting" | null>(null);
  const [bookOperation, runBookOperation] = useBookProgress();
  const [dialog, setDialog] = useState<Dialog>(null);
  const [choosingTool, setChoosingTool] = useState(false);
  const [prevActive, setPrevActive] = useState(active);
  if (prevActive !== active) {
    setPrevActive(active);
    if (!active && choosingTool) setChoosingTool(false);
  }
  const toolsButton = useRef<HTMLButtonElement>(null);
  const closeTools = useCallback(() => {
    setChoosingTool(false);
    toolsButton.current?.focus();
  }, []);
  const [notice, setNotice] = useState<{
    kind: "error" | "info";
    text: string;
  } | null>(null);
  /** Why changes are off for this Kobo; null when they're allowed. */
  const readOnly = device.read_only;
  const locked = busy !== null || readOnly !== null;
  /** A Kindle: Parallax can add and remove its books, nothing more. */
  const kindle = device.kind === "kindle";
  const name = brand(device);
  const hasLayout = useHasLayout();
  const anchor = useRef<string | null>(null);
  const rangeBase = useRef<ReadonlySet<string> | null>(null);
  const clearSelectionAnchor = useCallback(() => {
    anchor.current = null;
    rangeBase.current = null;
  }, []);
  const request = useRef({ generation: 0 });
  const { mode, setMode, sort, setSort } = useViewState<DeviceKey>(
    "device",
    DEVICE_KEYS,
    "grid",
  );

  const load = useCallback(() => {
    const state = request.current;
    const current = ++state.generation;
    return Promise.all([
      deviceBooks(device.mount),
      kindle ? Promise.resolve([]) : listCollections(device.mount),
    ])
      .then(([b, c]) => {
        if (current !== state.generation) return;
        setBooks(b);
        // Older Kindles list collections in a file Parallax can read.
        setCollections(kindle ? collectionsOf(b) : c);
      })
      .catch((e) => {
        if (current === state.generation) {
          setNotice({ kind: "error", text: String(e) });
        }
      });
  }, [device.mount, kindle]);

  useEffect(() => {
    const state = request.current;
    load();
    return () => {
      // A refresh or disconnect supersedes any outstanding device read.
      state.generation++;
    };
  }, [load, revision]);

  const inShelf = useMemo(
    () =>
      (books ?? []).filter(
        (b) => shelf === null || b.collections.includes(shelf),
      ),
    [books, shelf],
  );
  const covers = useMemo(
    () =>
      (books ?? []).flatMap((b) => {
        const lib = libraryByContentId.get(b.id);
        const key = deviceCoverSrc(b, lib);
        const path = deviceCoverPath(b, lib);
        return key && path ? [{ key, path }] : [];
      }),
    [books, libraryByContentId],
  );
  const { colorOf, loading: colorsLoading } = useCoverColors(
    sort?.key === "color",
    covers,
  );
  const sortColumns = useMemo(
    () => [
      ...deviceColumns,
      colorColumn<DeviceBook, DeviceKey>("color", (b) => {
        const key = deviceCoverSrc(b, libraryByContentId.get(b.id));
        return key ? colorOf(key) : generatedColor(b.title);
      }),
    ],
    [colorOf, libraryByContentId],
  );
  const shownSort = useSettledSort(sort, colorsLoading);
  const visible = useMemo(
    () => applySort(filterDeviceBooks(inShelf, query), shownSort, sortColumns),
    [inShelf, query, shownSort, sortColumns],
  );
  // A dialog left open when the Kobo goes away shouldn't return with it.
  useEffect(() => () => onAboutChange(false), [onAboutChange]);
  useAnnounce(
    active && books && query.trim()
      ? `${visible.length} of ${inShelf.length} books shown`
      : null,
    { delay: 700 },
  );
  const chosen = visible.filter((b) => selected.has(b.id));
  const removable = chosen.filter((b) => b.sideloaded);
  const importable = chosen.filter(
    (b) => b.sideloaded && !b.pending_import && !libraryByContentId.has(b.id),
  );
  const imported = chosen.filter((b) => !b.pending_import);
  const pendingState = (b: DeviceBook) => {
    if (b.pending_import) return "pending_import";
    const local = libraryByContentId.get(b.id);
    if (local && koboChanges.get(local.id) === "updated") return "updated";
  };

  const toggle = useCallback(
    (id: string, e: React.MouseEvent) =>
      setSelected((prev) =>
        clickSelect(
          prev,
          id,
          visible.map((b) => b.id),
          anchor,
          e,
          rangeBase,
        ),
      ),
    [visible],
  );
  const onShiftSelect = useCallback(
    (from: DeviceBook, to: DeviceBook) => {
      if (anchor.current === null) {
        anchor.current = from.id;
        rangeBase.current = null;
      }
      setSelected((prev) =>
        clickSelect(
          prev,
          to.id,
          visible.map((b) => b.id),
          anchor,
          { shiftKey: true, metaKey: false, ctrlKey: false },
          rangeBase,
        ),
      );
    },
    [visible],
  );
  const onNavigate = useCallback(() => {
    clearSelectionAnchor();
  }, [clearSelectionAnchor]);

  useAnnounce(notice?.text, { urgent: notice?.kind === "error", key: notice });

  /** Runs a device change with busy state, notices and a reload. */
  const run = async (action: () => Promise<string>) => {
    setBusy("working");
    setNotice(null);
    try {
      const text = await action();
      setNotice({ kind: "info", text });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      // A failed batch may still have changed some books.
      await load();
      onChanged();
      setBusy(null);
    }
  };

  const change = (changes: CollectionChange[], done: string) =>
    run(async () => {
      await changeCollections(device.mount, changes);
      return `${done} Eject to see the change on your Kobo.`;
    });

  const ids = (list: DeviceBook[]) => list.map((b) => b.id);
  const plural = (n: number, word: string) =>
    `${n} ${word}${n === 1 ? "" : "s"}`;

  const addTo = (name: string) => {
    change(
      [{ kind: "add", name, content_ids: ids(chosen) }],
      `Added ${plural(chosen.length, "book")} to “${name}”.`,
    );
    setSelected(new Set());
  };

  const removeFromShelf = () => {
    if (!shelf) return;
    change(
      [{ kind: "remove", name: shelf, content_ids: ids(chosen) }],
      `Removed ${plural(chosen.length, "book")} from “${shelf}”. They're still on your Kobo.`,
    );
    setSelected(new Set());
  };

  const deleteShelf = async (name: string) => {
    const ok = await ask(
      `Delete the collection “${name}”? The books stay on your Kobo.`,
      {
        title: "Delete collection",
        kind: "warning",
        okLabel: "Delete",
        cancelLabel: "Cancel",
      },
    );
    if (!ok) return;
    setShelf(null);
    change([{ kind: "delete", name }], `Deleted “${name}”.`);
  };

  const prepareRemove: PrepareRemoval<string> = async (contentIds) => {
    const ok = await ask(
      kindle
        ? `Remove ${plural(contentIds.length, "book")} from your Kindle? Its page numbers, cover and the Kindle's reading data for it are deleted too. Highlights already copied to your library stay there.`
        : `Remove ${plural(contentIds.length, "book")} from your Kobo? Reading progress and highlights are deleted too. A backup of the Kobo's database is made first.`,
      {
        title: `Remove from ${name}`,
        kind: "warning",
        okLabel: "Remove",
        cancelLabel: "Cancel",
      },
    );
    if (!ok) return null;
    return {
      starting: kindle ? "Removing…" : "Backing up Kobo…",
      run: async (report) => {
        const outcomes = await onRemove(contentIds, report);
        const failures = outcomes.flatMap(({ result }) =>
          "Err" in result ? [result.Err] : [],
        );
        if (failures.length)
          throw new Error(
            `${failures.length} could not be removed. ${failures[0]}`,
          );
      },
    };
  };

  const removeBooks = async () => {
    const contentIds = ids(removable);
    const removal = await prepareRemove(contentIds);
    if (!removal) return;
    run(async () => {
      try {
        await runBookOperation("Removing", removal.run, removal.starting);
      } finally {
        setSelected(new Set());
      }
      return `Removed ${plural(contentIds.length, "book")}. Eject to let your ${name} refresh its library.`;
    });
  };

  /** Adds books to the library: the given ones, or every book when null. */
  const importBooks = (contentIds: string[] | null) =>
    runBookOperation("Adding", (report) =>
      importFromDevice(device.mount, contentIds, report),
    );

  const addToLibrary = (contentIds: string[] | null) =>
    run(async () => {
      const outcomes = await importBooks(contentIds);
      setSelected(new Set());
      onLibraryChanged();
      onBooksAdded(
        outcomes.flatMap((o) =>
          "Ok" in o.result && o.result.Ok.kind === "added"
            ? [o.result.Ok.book_id]
            : [],
        ),
      );
      return summarizeDeviceImport(outcomes);
    });

  /** Brings every book into the library, then looks up series and genres. */
  const organise = () =>
    run(async () => {
      const outcomes = await importBooks(null);
      onLibraryChanged();
      const ids = new Set([...libraryByContentId.values()].map((b) => b.id));
      for (const o of outcomes) {
        if ("Ok" in o.result && o.result.Ok.kind !== "skipped")
          ids.add(o.result.Ok.book_id);
      }
      if (ids.size) setDialog({ kind: "enhance", ids: [...ids] });
      return ids.size
        ? summarizeDeviceImport(outcomes)
        : `None of the books on this ${name} can be added to your library.`;
    });

  const markAs = (
    status: DeviceBook["read_status"],
    resetPosition: boolean,
    resetTime: boolean,
    done: string,
  ) =>
    run(async () => {
      await setReadingStatus(
        device.mount,
        ids(imported),
        status,
        resetPosition,
        resetTime,
      );
      setSelected(new Set());
      return `${done} Eject to see the change on your Kobo.`;
    });

  const applyLayout = () =>
    run(async () => {
      const n = await setReadingLayout(device.mount, ids(imported));
      setSelected(new Set());
      return `Set your reading layout on ${plural(n, "book")}. Eject to see it on your Kobo.`;
    });

  const tidy = () =>
    run(async () => {
      const n = await tidyDevice(device.mount);
      return n
        ? `Removed ${plural(n, "hidden macOS file")}.`
        : "No macOS clutter found.";
    });

  const eject = async () => {
    setBusy("ejecting");
    try {
      await ejectDevice(device.mount);
      onEjected();
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
      setBusy(null);
    }
  };

  const findDuplicates = () => {
    const byId = new Map((books ?? []).map((b) => [b.id, b]));
    setDialog({
      kind: "duplicates",
      groups: deviceDuplicates(device.mount).then((groups) =>
        deviceReviewGroups(groups, byId, (b) =>
          deviceCoverSrc(b, libraryByContentId.get(b.id)),
        ),
      ),
    });
  };

  /** A Kobo menu command: shows this view, then does what its button does. */
  const shown = (run: () => void, enabled: boolean) => ({
    run: () => {
      onShow();
      run();
    },
    enabled,
  });
  useMenuCommands({
    "kobo.addAll": shown(() => void addToLibrary(null), busy === null),
    "kobo.organise": shown(() => void organise(), !locked && !kindle),
    "kobo.rules": shown(
      () => setDialog({ kind: "rules" }),
      readOnly === null && !kindle,
    ),
    "kobo.folders": shown(
      () => setDialog({ kind: "folders" }),
      !locked && !kindle,
    ),
    "kobo.duplicates": shown(findDuplicates, busy === null && !kindle),
    "kobo.revert": shown(onRevert, busy === null && !kindle),
    "kobo.tidy": shown(() => void tidy(), busy === null && !kindle),
    "kobo.check": shown(
      () => setDialog({ kind: "check" }),
      busy === null && !kindle,
    ),
    "kobo.about": shown(() => onAboutChange(true), true),
    ...(active && {
      "view.grid": { run: () => setMode("grid"), checked: mode === "grid" },
      "view.list": { run: () => setMode("list"), checked: mode === "list" },
      ...sortCommands(sort, setSort, DEVICE_KEYS),
    }),
  });

  const koboToolGroups: ToolGroup[] = [
    {
      name: "Books & collections",
      tools: [
        {
          name: "Add all to library",
          about:
            "Copy every book you added yourself into your library as plain EPUBs. Store books are skipped.",
          art: "to-library",
          disabled: busy !== null,
          onPick: () => addToLibrary(null),
        },
        {
          name: "Automatic collections",
          about:
            "Sort books into collections on your Kobo using rules for series, genres and tags.",
          art: "rules",
          disabled: locked,
          onPick: () => setDialog({ kind: "rules" }),
        },
        {
          name: "Folders to collections",
          about:
            "Turn the folders your books sit in on your Kobo into collections.",
          art: "folders",
          disabled: locked,
          onPick: () => setDialog({ kind: "folders" }),
        },
        {
          name: "Find duplicates",
          about:
            "Compare copies of the same book on your Kobo and choose which to keep.",
          art: "duplicates",
          disabled: busy !== null,
          onPick: findDuplicates,
        },
      ],
    },
    {
      name: "Device care",
      tools: [
        {
          name: "Revert changes",
          about: "Restore your Kobo's database to how it was before a change.",
          art: "revert",
          disabled: busy !== null,
          onPick: onRevert,
        },
        {
          name: "Remove macOS clutter",
          about: "Delete hidden ._ files macOS leaves on your Kobo.",
          art: "clutter",
          disabled: busy !== null,
          onPick: tidy,
        },
        {
          name: "Check this Kobo",
          about: "Check your Kobo's database and files for problems.",
          art: "check",
          disabled: busy !== null,
          onPick: () => setDialog({ kind: "check" }),
        },
        {
          name: "About this Kobo",
          about:
            "See your Kobo's model, firmware, storage and a device report.",
          art: "about-device",
          onPick: () => onAboutChange(true),
        },
      ],
    },
  ];

  return (
    <>
      <div className="body">
        <nav className="sidebar" aria-label="Collections">
          <button
            className={`shelf ${shelf === null ? "active" : ""}`}
            aria-current={shelf === null || undefined}
            onClick={() => setShelf(null)}
          >
            All books
            <span className="muted">{books?.length ?? ""}</span>
          </button>
          <div className="sidebar-heading">
            Collections
            {!kindle && (
              <button
                className="icon"
                title="New collection"
                aria-label="New collection"
                disabled={readOnly !== null}
                onClick={() => setDialog({ kind: "new", addSelected: false })}
              >
                +
              </button>
            )}
          </div>
          {collections.length === 0 && (
            <p className="muted sidebar-empty">
              {kindle
                ? "Your Kindle keeps its collections where Parallax can't reach them."
                : "No collections yet."}
            </p>
          )}
          <div className="shelf-list">
            {collections.map((c) => (
              <button
                key={c.name}
                className={`shelf ${shelf === c.name ? "active" : ""}`}
                aria-current={shelf === c.name || undefined}
                title={c.name}
                onClick={() => {
                  setShelf(c.name);
                  setSelected(new Set());
                  clearSelectionAnchor();
                }}
              >
                <span className="shelf-name">{c.name}</span>
                <span className="muted">{c.book_count}</span>
              </button>
            ))}
          </div>
          {kindle && (
            <div
              className="sidebar-foot"
              role="group"
              aria-label={`${name} tools`}
            >
              <section
                className="sidebar-tool-group"
                aria-labelledby="device-book-tools"
              >
                <h2 id="device-book-tools">Books</h2>
                <button
                  className="link"
                  onClick={() => addToLibrary(null)}
                  disabled={busy !== null}
                  title="Copy every book you added yourself into your library, as plain EPUBs. Store books are skipped."
                >
                  <LibraryBig />
                  Add all to library
                </button>
              </section>
              <section
                className="sidebar-tool-group"
                aria-labelledby="device-care-tools"
              >
                <h2 id="device-care-tools">Device care</h2>
                <button className="link" onClick={() => onAboutChange(true)}>
                  <Info />
                  About this {name}…
                </button>
              </section>
            </div>
          )}
        </nav>

        <main className="content">
          {readOnly && (
            <p className="notice notice-info read-only-banner">
              Parallax only reads this {name}: {readOnly}. You can browse it and
              add its books to your library. To help add support, save a device
              report from {kindle ? "" : "Kobo tools › "}About this {name}.
            </p>
          )}
          <div className="device-toolbar">
            {shelf ? (
              <>
                <strong>{shelf}</strong>
                {!kindle && (
                  <>
                    <button
                      className="link"
                      onClick={() => setDialog({ kind: "rename", name: shelf })}
                      disabled={locked}
                    >
                      Rename
                    </button>
                    <button
                      className="link danger"
                      onClick={() => deleteShelf(shelf)}
                      disabled={locked}
                    >
                      Delete
                    </button>
                  </>
                )}
              </>
            ) : (
              <span className="muted">
                {books ? summarize(books) : `Reading your ${name}…`}
              </span>
            )}
            {!kindle && (
              <button
                className="secondary"
                ref={toolsButton}
                aria-haspopup="dialog"
                aria-expanded={choosingTool}
                onClick={() => setChoosingTool(true)}
              >
                <SlidersHorizontal />
                Kobo tools
              </button>
            )}
            <span className="spacer" />
            {chosen.length > 0 && (
              <span className="muted">{chosen.length} selected</span>
            )}
            <ViewControls
              mode={mode}
              onMode={setMode}
              sort={sort}
              onSort={setSort}
              columns={sortColumns}
              note={colorsLoading ? "Reading cover colours…" : null}
            />
          </div>
          <div className="scroll">
            {books && visible.length === 0 ? (
              <div className="empty">
                {!query && <ShelfArt />}
                <p className="muted">
                  {query
                    ? `No books match “${query}”.`
                    : shelf
                      ? "This collection is empty. Select books and use Add to collection."
                      : `No books on this ${name} yet. Send some from your library.`}
                </p>
              </div>
            ) : mode === "grid" ? (
              <BookGrid
                items={visible}
                keyOf={deviceBookId}
                size={books?.length ?? 0}
                keep={only(selected)}
                onShiftSelect={onShiftSelect}
                onNavigate={onNavigate}
                render={(b) => {
                  const lib = libraryByContentId.get(b.id);
                  return (
                    <DeviceCard
                      key={b.id}
                      book={b}
                      cover={deviceCoverSrc(b, lib)}
                      pending={pendingState(b)}
                      selected={selected.has(b.id)}
                      onSelect={toggle}
                    />
                  );
                }}
              />
            ) : (
              <div
                className="book-list device-list"
                role="group"
                aria-label="Books"
                style={
                  {
                    "--tracks": listTracks(deviceColumns),
                  } as React.CSSProperties
                }
              >
                <SortHeader
                  columns={deviceColumns}
                  sort={sort}
                  onSort={setSort}
                />
                <BookRows
                  groups={[{ name: null, members: visible }]}
                  keyOf={deviceBookId}
                  size={books?.length ?? 0}
                  keep={only(selected)}
                  onShiftSelect={onShiftSelect}
                  onNavigate={onNavigate}
                  render={(b) => {
                    const lib = libraryByContentId.get(b.id);
                    const src = deviceCoverSrc(b, lib);
                    const pending = pendingState(b);
                    return (
                      <button
                        key={b.id}
                        className={`list-row ${selected.has(b.id) ? "selected" : ""}`}
                        aria-pressed={selected.has(b.id)}
                        onClick={(e) => toggle(b.id, e)}
                      >
                        <span className="thumb">
                          {src ? (
                            <img
                              src={src}
                              alt=""
                              loading="eager"
                              decoding="sync"
                            />
                          ) : (
                            <GeneratedCover title={b.title} size="mini" />
                          )}
                        </span>
                        <span className="row-main">
                          <span className="row-title">{b.title}</span>
                          {pending && (
                            <span
                              className={`row-sub kobo-status kobo-${pending}`}
                            >
                              {deviceStateLabel[pending]}
                            </span>
                          )}
                          {b.collections.length > 0 && (
                            <span className="row-sub">
                              {b.collections.join(", ")}
                            </span>
                          )}
                        </span>
                        <span className="cell muted">
                          {b.author ?? "Unknown author"}
                        </span>
                        <span className="cell muted">
                          {b.series
                            ? `${b.series}${b.series_number ? ` #${b.series_number}` : ""}`
                            : ""}
                        </span>
                        <span className={`cell end status-${b.read_status}`}>
                          {!b.pending_import && statusLabel(b)}
                        </span>
                        <span className="cell end" data-column="last_read">
                          {shortDate(b.last_read)}
                        </span>
                        <span className="cell end muted" data-column="added">
                          {shortDate(b.added)}
                        </span>
                      </button>
                    );
                  }}
                />
              </div>
            )}
          </div>
        </main>
      </div>

      <footer className="actions">
        {bookOperation ? (
          <BookProgressBar operation={bookOperation} />
        ) : notice ? (
          <span className={`notice notice-${notice.kind}`}>{notice.text}</span>
        ) : (
          <span className="notice notice-info">{selectionHint()}</span>
        )}
        <span className="spacer" />
        <button className="secondary" onClick={eject} disabled={busy !== null}>
          <Eject />
          {busy === "ejecting" ? "Ejecting…" : `Eject ${name}`}
        </button>
        {shelf && !kindle && (
          <button
            className="secondary"
            onClick={removeFromShelf}
            disabled={chosen.length === 0 || locked}
          >
            <FolderMinus />
            Remove from collection
          </button>
        )}
        {!kindle && (
          <ActionMenu
            label="Mark as"
            icon={<BookmarkCheck />}
            disabled={imported.length === 0 || locked}
            items={[
              {
                label: "Finished",
                onPick: () =>
                  markAs(
                    "finished",
                    false,
                    false,
                    `Marked ${plural(imported.length, "book")} finished.`,
                  ),
              },
              {
                label: "Unread (start over)",
                onPick: () =>
                  markAs(
                    "unread",
                    true,
                    false,
                    `Marked ${plural(imported.length, "book")} unread.`,
                  ),
              },
              ...(device.capabilities.reading_time
                ? [
                    {
                      label: "Unread, and clear reading time",
                      onPick: () =>
                        markAs(
                          "unread",
                          true,
                          true,
                          `Marked ${plural(imported.length, "book")} unread and cleared reading time.`,
                        ),
                    },
                  ]
                : []),
            ]}
          />
        )}
        {hasLayout && !kindle && (
          <button
            className="secondary"
            onClick={applyLayout}
            disabled={imported.length === 0 || locked}
            title="Give these books the font and layout from Settings › Kobo"
          >
            <Type />
            Set layout
          </button>
        )}
        {importable.length > 0 && (
          <button
            className="secondary"
            onClick={() => addToLibrary(ids(importable))}
            disabled={busy !== null}
            title="Copy these books into your library as EPUBs"
          >
            <LibraryBig />
            {`Add ${importable.length} to library`}
          </button>
        )}
        {!kindle && (
          <CollectionMenu
            label="Add to collection"
            collections={collections.filter((c) => c.name !== shelf)}
            disabled={chosen.length === 0 || locked}
            onPick={addTo}
            onNew={() => setDialog({ kind: "new", addSelected: true })}
          />
        )}
        <button
          className="primary danger-fill"
          onClick={removeBooks}
          disabled={removable.length === 0 || locked}
        >
          <Trash2 />
          {removable.length
            ? `Remove ${removable.length} from ${name}`
            : `Remove from ${name}`}
        </button>
      </footer>

      {dialog?.kind === "new" && (
        <NameDialog
          title={
            dialog.addSelected
              ? `New collection with ${plural(chosen.length, "book")}`
              : "New collection"
          }
          confirmLabel="Create"
          onClose={() => setDialog(null)}
          onSubmit={async (name) => {
            const changes: CollectionChange[] = dialog.addSelected
              ? [{ kind: "add", name, content_ids: ids(chosen) }]
              : [{ kind: "create", name }];
            await changeCollections(device.mount, changes);
            setSelected(new Set());
            setNotice({
              kind: "info",
              text: `Created “${name}”. Eject to see it on your Kobo.`,
            });
            await load();
            onChanged();
          }}
        />
      )}
      {dialog?.kind === "rename" && (
        <NameDialog
          title="Rename collection"
          initial={dialog.name}
          confirmLabel="Rename"
          onClose={() => setDialog(null)}
          onSubmit={async (name) => {
            await changeCollections(device.mount, [
              { kind: "rename", from: dialog.name, to: name },
            ]);
            setShelf(name);
            setNotice({
              kind: "info",
              text: `Renamed to “${name}”. Eject to see it on your Kobo.`,
            });
            await load();
            onChanged();
          }}
        />
      )}
      {dialog?.kind === "enhance" && (
        <EnhanceReview
          ids={dialog.ids}
          mount={device.mount}
          onApplied={() => onLibraryChanged()}
          kobo={{
            isOnKobo: () => true,
            update: async (ids) => {
              const outcomes = await onUpdate(ids);
              load();
              onChanged();
              const failed = outcomes.find((o) => "Err" in o.result);
              if (failed && "Err" in failed.result)
                throw new Error(failed.result.Err);
            },
            collections: () => setDialog({ kind: "rules" }),
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "rules" && (
        <RulesDialog
          mount={device.mount}
          onClose={() => setDialog(null)}
          onApplied={(n) => {
            setNotice({
              kind: "info",
              text: `Filed ${plural(n, "book")} into collections. Eject to see them on your Kobo.`,
            });
            load();
            onChanged();
          }}
        />
      )}
      {dialog?.kind === "duplicates" && (
        <DuplicateReview
          place="Kobo"
          groups={dialog.groups}
          prepareRemove={prepareRemove}
          dismiss={(key) => dismissDuplicates(key, device.mount)}
          onChanged={() => {
            load();
            onChanged();
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "check" && (
        <KoboCheck
          mount={device.mount}
          onRemove={onRemove}
          onChanged={() => {
            load();
            onChanged();
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {/* In the body: this panel is hidden while another tab is showing. */}
      {about &&
        createPortal(
          kindle ? (
            <AboutKindle
              device={device}
              books={books?.length ?? null}
              onClose={() => onAboutChange(false)}
            />
          ) : (
            <AboutKobo
              device={device}
              titles={new Map((books ?? []).map((b) => [b.id, b.title]))}
              onClose={() => onAboutChange(false)}
            />
          ),
          document.body,
        )}
      {active && choosingTool && !kindle && (
        <LibraryTools
          title="Kobo tools"
          featured={{
            name: "Enhance and organise",
            about:
              "Add your Kobo's books to your library, fill in series and genres, and make collections from them.",
            art: "tune-up",
            disabled: locked,
            onPick: organise,
          }}
          groups={koboToolGroups}
          onClose={closeTools}
        />
      )}
      {dialog?.kind === "folders" && (
        <FolderImport
          mount={device.mount}
          onClose={() => setDialog(null)}
          onDone={(n) => {
            setNotice({
              kind: "info",
              text: `Created ${plural(n, "collection")}. Eject to see them on your Kobo.`,
            });
            load();
            onChanged();
          }}
        />
      )}
    </>
  );
}
