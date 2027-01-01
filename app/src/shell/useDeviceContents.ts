// What the connected device holds of the library: its copies, collections and
// what's changed on it since it was connected. Everything is kept with the
// connection it was read from, so nothing read from one device is ever shown
// for the next.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  Collection,
  DeviceBook,
  DeviceInfo,
  OnDevice,
} from "../api/bindings";
import { listCollections } from "../api/collections";
import { booksOnDevice, deviceBooks } from "../api/devices";
import type { Book } from "../api/library";
import { onSettingChange } from "../api/settings";
import type { DeviceCopyState, DeviceState } from "../library";
import type { BookFacts } from "../libraryFilter";

type DeviceChange = "updated" | "removed";

const NO_CHANGES = new Map<number, DeviceChange>();
const NO_COPIES = new Map<number, OnDevice>();

export function useDeviceContents(device: DeviceInfo | null, books: Book[]) {
  /** The connection answers are wanted for; null once it ends. */
  const active = useRef<DeviceInfo | null>(null);
  const copyRequest = useRef(0);
  const [copies, setCopies] = useState<{
    device: DeviceInfo;
    byId: Map<number, OnDevice>;
  } | null>(null);
  const onDevice = copies?.device === device ? copies.byId : NO_COPIES;
  const [changed, setChanged] = useState<{
    device: DeviceInfo;
    byId: Map<number, DeviceChange>;
  } | null>(null);
  const changes = changed?.device === device ? changed.byId : NO_CHANGES;
  const [collections, setCollections] = useState<Collection[]>([]);
  const [catalog, setCatalog] = useState<{
    device: DeviceInfo;
    byId: Map<string, DeviceBook>;
  } | null>(null);
  /** Counts what may have changed the device, for views that read it. */
  const [revision, setRevision] = useState(0);

  /** Whether `target` is still the connection in use. */
  const isConnected = useCallback(
    (target: DeviceInfo) => active.current === target,
    [],
  );
  const touch = useCallback(() => setRevision((revision) => revision + 1), []);

  const refreshCopies = useCallback(
    async (d: DeviceInfo | null, reload = false) => {
      if (!d || d.unavailable || active.current !== d) return;
      const request = ++copyRequest.current;
      const list = await booksOnDevice(d.mount, reload).catch(() => null);
      if (list && active.current === d && copyRequest.current === request) {
        setCopies({
          device: d,
          byId: new Map(list.map((o) => [o.book_id, o])),
        });
      }
    },
    [],
  );

  /** Lists its collections again, keeping the ones shown if it can't. */
  const refreshCollections = useCallback(
    (d: DeviceInfo) =>
      listCollections(d.mount).then(
        (list) => {
          if (active.current === d) setCollections(list);
        },
        () => {},
      ),
    [],
  );

  useEffect(() => {
    if (!device) return;
    const unlisten = onSettingChange(({ key }) => {
      if (key.startsWith("comic_")) void refreshCopies(device, true);
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  }, [device, refreshCopies]);

  // When a Kobo connects: learn which library books are on it, and list its
  // collections.
  useEffect(() => {
    let alive = true;
    active.current = device;
    void refreshCopies(device);
    const shelves = device?.capabilities.native_collections
      ? listCollections(device.mount).catch(() => [])
      : Promise.resolve([]);
    shelves.then((list) => alive && setCollections(list));
    return () => {
      alive = false;
      active.current = null;
    };
  }, [device, refreshCopies]);

  // Read again whenever what's on the Kobo or its collections change.
  useEffect(() => {
    if (!device) return;
    let alive = true;
    deviceBooks(device.mount)
      .then((list) => {
        if (alive)
          setCatalog({ device, byId: new Map(list.map((b) => [b.id, b])) });
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [device, onDevice, collections, revision]);

  const markChanged = useCallback(
    (target: DeviceInfo, ids: number[], change: DeviceChange) => {
      if (!ids.length || active.current !== target) return;
      setChanged((previous) => {
        const byId = new Map(previous?.device === target ? previous.byId : []);
        for (const id of ids) byId.set(id, change);
        return { device: target, byId };
      });
    },
    [],
  );
  const markUpdated = useCallback(
    (target: DeviceInfo, ids: number[]) => markChanged(target, ids, "updated"),
    [markChanged],
  );
  const markRemoved = useCallback(
    (target: DeviceInfo, ids: number[]) => {
      if (!ids.length || active.current !== target) return;
      markChanged(target, ids, "removed");
      setCopies((previous) => {
        if (previous?.device !== target) return previous;
        const byId = new Map(previous.byId);
        for (const id of ids) byId.delete(id);
        return { device: target, byId };
      });
    },
    [markChanged],
  );
  const clearChanges = useCallback(() => setChanged(null), []);

  const entries = catalog?.device === device ? catalog?.byId : undefined;
  /** What to show on a book in the library. */
  const stateOf = useCallback(
    (b: Book): DeviceState => {
      const copy = onDevice.get(b.id);
      const change = changes.get(b.id);
      if (!copy) return change === "removed" ? change : undefined;
      if (entries?.get(copy.content_id)?.pending_import)
        return "pending_import";
      if (copy.stale) return "stale";
      return change === "updated" ? change : "on";
    },
    [onDevice, entries, changes],
  );
  const copyState = useCallback(
    (b: Book): DeviceCopyState => {
      const copy = onDevice.get(b.id);
      return copy && (copy.stale ? "stale" : "on");
    },
    [onDevice],
  );
  const facts = useMemo<BookFacts>(
    () => ({
      deviceState: copyState,
      collectionsOf: (b) => {
        const contentId = onDevice.get(b.id)?.content_id;
        return (contentId && entries?.get(contentId)?.collections) || [];
      },
    }),
    [copyState, onDevice, entries],
  );
  const libraryBooks = useMemo(() => {
    const byId = new Map(books.map((b) => [b.id, b]));
    const map = new Map<string, Book>();
    for (const o of onDevice.values()) {
      const b = byId.get(o.book_id);
      if (b) map.set(o.content_id, b);
    }
    return map;
  }, [books, onDevice]);
  const hasPending = useMemo(
    () => [...(entries?.values() ?? [])].some((b) => b.pending_import),
    [entries],
  );

  return {
    /** Copies of library books, by library id. */
    onDevice,
    /** They've been read since the device connected. */
    copiesRead: device !== null && copies?.device === device,
    /** What was done to copies since the device connected, by library id. */
    changes,
    /** Ejecting would show something new on the device. */
    ejectShowsChanges: changes.size > 0 || hasPending,
    /** The library books on it, by the device's own id for each. */
    libraryBooks,
    collections,
    revision,
    stateOf,
    facts,
    isConnected,
    refreshCopies,
    refreshCollections,
    touch,
    markUpdated,
    markRemoved,
    clearChanges,
  };
}

export type DeviceContents = ReturnType<typeof useDeviceContents>;
