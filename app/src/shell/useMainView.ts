// Which tab is showing, and which of Reading's sources.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  saveReadingSource,
  savedReadingSource,
  type ReadingSource,
} from "../components/ReadingTab";
import { rememberView, usePreferences, type View } from "../preferences";

/** `connected`: the device tab only exists while there's a device. */
export function useMainView(connected: boolean) {
  const [view, show] = useState<View>("library");
  // Opens on the view Settings says, once it's known.
  const themed = usePreferences(show);
  const shownOnce = useRef(false);
  useEffect(() => {
    // The first render is the default view, not one the user chose.
    if (!shownOnce.current) {
      shownOnce.current = true;
      return;
    }
    rememberView(view);
  }, [view]);

  const [readingSource, setReadingSourceState] =
    useState<ReadingSource>(savedReadingSource);
  const setReadingSource = useCallback((source: ReadingSource) => {
    setReadingSourceState(source);
    saveReadingSource(source);
  }, []);

  const active = !connected && view === "device" ? "library" : view;
  // Reading mounts the first time it's opened and stays, hidden, after that
  // (engineering/decisions/retained-views.md). App prefetches its data.
  const [readingOpened, setReadingOpened] = useState(false);
  if (active === "reading" && !readingOpened) setReadingOpened(true);

  return {
    active,
    show,
    themed,
    readingOpened,
    readingSource,
    setReadingSource,
  };
}

export type MainView = ReturnType<typeof useMainView>;
