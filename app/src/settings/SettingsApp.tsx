import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { showWindow } from "../api/windows";
import {
  Archive,
  BookImage,
  BookOpen,
  Library,
  Settings2,
  Tablet,
  Wrench,
} from "lucide-react";
import { tabList } from "../a11y/roving";
import { appTheme, followTheme } from "../design/theme";
import { BackupsPane } from "./BackupsPane";
import {
  AdvancedPane,
  ComicsPane,
  GeneralPane,
  KoboPane,
  LibraryPane,
} from "./panes";
import { KindlePane } from "./KindlePane";
import { ReaderPane } from "./ReaderPane";
import { useSettings } from "./useSettings";

const TABS = [
  { id: "general", label: "General", icon: Settings2 },
  { id: "library", label: "Library", icon: Library },
  { id: "kobo", label: "Kobo", icon: Tablet },
  { id: "kindle", label: "Kindle", icon: Tablet },
  { id: "comics", label: "Comics", icon: BookImage },
  { id: "backups", label: "Backups", icon: Archive },
  { id: "reader", label: "Reader", icon: BookOpen },
  { id: "advanced", label: "Advanced", icon: Wrench },
] as const;
export type Tab = (typeof TABS)[number]["id"];

const TAB_KEY = "settings-tab";

/** The tab last open, a per-window convenience that may be unavailable. */
function rememberedTab(): Tab {
  try {
    const saved = localStorage.getItem(TAB_KEY);
    if (TABS.some((t) => t.id === saved)) return saved as Tab;
  } catch {
    // Storage can be blocked; start on General.
  }
  return "general";
}

export function SettingsApp() {
  const [tab, setTab] = useState<Tab>(rememberedTab);
  const [error, setError] = useState<string | null>(null);
  const onError = useCallback((message: string) => setError(message), []);
  const { values, set, reader, setAppearance } = useSettings(onError);
  const theme = useRef<ReturnType<typeof followTheme> | null>(null);
  const shown = useRef(false);

  const ready = values !== null && reader !== null;
  const themeValue = values?.theme;
  useEffect(() => {
    if (!values) return;
    if (theme.current) theme.current.set(appTheme(themeValue));
    else theme.current = followTheme(appTheme(themeValue));
  }, [values, themeValue]);
  useEffect(() => () => theme.current?.stop(), []);

  // Shown once there's something to show, like the main window.
  useEffect(() => {
    if ((!ready && !error) || shown.current) return;
    shown.current = true;
    if (isTauri()) void showWindow().catch(console.error);
  }, [ready, error]);

  const choose = (next: Tab) => {
    setTab(next);
    try {
      localStorage.setItem(TAB_KEY, next);
    } catch {
      // Not remembered; nothing else depends on it.
    }
  };

  return (
    <div className="settings">
      <header>
        <h1 className="sr-only">Settings</h1>
        <div
          className="settings-tabs"
          role="tablist"
          aria-label="Settings"
          ref={tabList}
        >
          {TABS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              role="tab"
              id={`tab-${id}`}
              aria-selected={tab === id}
              aria-controls="settings-pane"
              onClick={() => choose(id)}
            >
              <Icon aria-hidden="true" />
              <span>{label}</span>
            </button>
          ))}
        </div>
      </header>
      {error && (
        <p className="settings-error" role="alert">
          {error}
          <button className="link" onClick={() => setError(null)}>
            Dismiss
          </button>
        </p>
      )}
      <main className="settings-pane">
        <div id="settings-pane" role="tabpanel" aria-labelledby={`tab-${tab}`}>
          {ready && (
            <>
              {tab === "general" && <GeneralPane values={values} set={set} />}
              {tab === "library" && <LibraryPane values={values} set={set} />}
              {tab === "kobo" && <KoboPane values={values} set={set} />}
              {tab === "kindle" && <KindlePane values={values} set={set} />}
              {tab === "comics" && <ComicsPane values={values} set={set} />}
              {tab === "backups" && <BackupsPane onError={onError} />}
              {tab === "reader" && (
                <ReaderPane settings={reader} onChange={setAppearance} />
              )}
              {tab === "advanced" && <AdvancedPane onError={onError} />}
            </>
          )}
        </div>
      </main>
    </div>
  );
}
