// Running one of App's hooks on its own, in StrictMode as the app does.
import { act, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { onTestFinished, vi } from "vitest";
import type { DeviceInfo, OnDevice } from "../api/bindings";
import type { Book } from "../api/library";
import { bookId, contentId, deviceAddress, deviceSerial } from "../dev/ids";

/** What `use` returns, as of its latest render. */
export async function renderHook<P, R>(use: (props: P) => R, props: P) {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const result = {} as { current: R };
  function Probe({ with: props }: { with: P }) {
    result.current = use(props);
    return null;
  }
  const root = createRoot(document.createElement("div"));
  const render = (props: P) =>
    act(async () =>
      root.render(
        <StrictMode>
          <Probe with={props} />
        </StrictMode>,
      ),
    );
  onTestFinished(async () => {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  });
  await render(props);
  return { result, render };
}

/** A promise to settle by hand. */
export function later<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

export const kobo = (serial = "one"): DeviceInfo => ({
  kind: "kobo",
  mount: deviceAddress("/kobo"),
  serial: deviceSerial(serial),
  model: "Kobo Clara",
  firmware: "4.38.23697",
  capabilities: {
    native_collections: true,
    series: true,
    reading_progress: true,
    reading_time: true,
  },
  screen: { width: 1264, height: 1680, colour: false, source: "model" },
  read_only: null,
  transport: "drive",
  unavailable: null,
  tested: true,
});

export const book = (id: number): Book =>
  ({
    id: bookId(id),
    title: `Book ${id}`,
    authors: [],
    tags: [],
    format: "epub",
  }) as Partial<Book> as Book;

export const copyOf = (id: number, stale = false): OnDevice =>
  ({
    book_id: bookId(id),
    content_id: contentId(`file:${id}`),
    stale,
  }) as Partial<OnDevice> as OnDevice;
