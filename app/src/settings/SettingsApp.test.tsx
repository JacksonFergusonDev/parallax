// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { setPlatformForTest, type Platform } from "../platform";
import { DEFAULT_SETTINGS } from "../reader/backend";
import { formatBytes } from "../formatBytes";
import { deletesNow } from "./BackupsPane";
import { SettingsApp } from "./SettingsApp";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: () => false,
  convertFileSrc: (path: string) => path,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), open: vi.fn() }));

describe("backup sizes", () => {
  it("reads like Finder", () => {
    expect(formatBytes(0)).toBe("Nothing");
    expect(formatBytes(23_400_000)).toBe("23.4 MB");
    expect(formatBytes(500_000_000)).toBe("500 MB");
    expect(formatBytes(2_000_000_000)).toBe("2 GB");
  });

  it("warns only when a change would delete backups now", () => {
    const current = {
      policy: { keep: "history" as const, max_bytes: 500_000_000 },
      used_bytes: 300_000_000,
    };
    expect(deletesNow(current, { keep: "latest", max_bytes: null })).toMatch(
      /Older backups/,
    );
    expect(
      deletesNow(current, { keep: "history", max_bytes: 250_000_000 }),
    ).toMatch(/300 MB.*250 MB/);
    expect(
      deletesNow(current, { keep: "history", max_bytes: 1_000_000_000 }),
    ).toBeNull();
    expect(
      deletesNow(current, { keep: "history", max_bytes: null }),
    ).toBeNull();
  });
});

describe("Settings window", () => {
  let root: Root;
  let host: HTMLDivElement;
  let stored: Record<string, string | null>;
  let policy: { keep: string; max_bytes: number | null };

  const calls = (command: string) =>
    vi.mocked(invoke).mock.calls.filter(([c]) => c === command);
  const button = (text: string) =>
    [...host.querySelectorAll("button")].find(
      (b) => b.textContent?.trim() === text,
    ) as HTMLButtonElement;
  const labelled = (text: string) =>
    [...host.querySelectorAll("label")]
      .find((l) => l.textContent?.includes(text))!
      .querySelector("input") as HTMLInputElement;
  const select = (text: string) => {
    const label = [...host.querySelectorAll("label")].find(
      (l) => l.textContent?.trim() === text,
    ) as HTMLLabelElement;
    return host.querySelector(`[id="${label.htmlFor}"]`) as HTMLSelectElement;
  };
  const settle = () =>
    act(async () => {
      for (let i = 0; i < 5; i++) await Promise.resolve();
    });
  const click = async (element: HTMLElement) => {
    await act(async () => element.click());
    await settle();
  };
  const change = async (element: HTMLSelectElement, value: string) => {
    await act(async () => {
      element.value = value;
      element.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await settle();
  };
  const tab = (name: string) =>
    click(
      [...host.querySelectorAll('[role="tab"]')].find((t) =>
        t.textContent?.includes(name),
      ) as HTMLElement,
    );
  const remountFor = async (platform: Platform) => {
    setPlatformForTest(platform);
    localStorage.clear();
    act(() => root.unmount());
    root = createRoot(host);
    await act(async () => root.render(<SettingsApp />));
    await settle();
  };

  beforeEach(async () => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    setPlatformForTest("macos");
    window.matchMedia = vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })) as unknown as typeof window.matchMedia;
    localStorage.clear();
    stored = {};
    policy = { keep: "history", max_bytes: 500_000_000 };
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      switch (command) {
        case "settings_all":
          return { ...stored };
        case "reader_settings_get":
          return { ...DEFAULT_SETTINGS };
        case "setting_set":
          stored[a.key as string] = a.value as string | null;
          return null;
        case "backup_settings":
          return { policy, used_bytes: 23_400_000 };
        case "backup_settings_set":
          policy = a.policy as typeof policy;
          return { policy, used_bytes: 2_000_000 };
        case "kindle_email_settings":
          return {
            to: "",
            host: "",
            port: null,
            user: "",
            from: "",
            tls: false,
            password_saved: false,
          };
        case "reader_settings_set":
        case "settings_reset":
          return null;
        default:
          throw new Error(`unexpected ${command}`);
      }
    });
    host = document.body.appendChild(document.createElement("div"));
    root = createRoot(host);
    await act(async () => root.render(<SettingsApp />));
    await settle();
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    setPlatformForTest(null);
    vi.clearAllMocks();
    delete document.documentElement.dataset.theme;
  });

  it("changes the theme at once, and System clears it", async () => {
    expect(document.documentElement.dataset.theme).toBe("light");
    for (const [label, scheme] of [
      ["Sepia", "light"],
      ["Mist", "light"],
      ["Pine", "dark"],
      ["Dusk", "dark"],
    ]) {
      await click(button(label));
      const value = label.toLowerCase();
      expect(calls("setting_set").at(-1)?.[1]).toEqual({ key: "theme", value });
      expect(document.documentElement.dataset.theme).toBe(value);
      expect(document.documentElement.style.colorScheme).toBe(scheme);
    }
    await click(button("System"));
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "theme",
      value: null,
    });
    expect(document.documentElement.dataset.theme).toBe("light");
  });

  it("saves Kobo choices as their non-default values", async () => {
    await tab("Kobo");
    const rules = labelled("Apply grouping rules automatically");
    expect(rules.checked).toBe(true);
    await click(rules);
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "kobo_rules",
      value: "off",
    });
    const eject = labelled("Eject the Kobo");
    expect(eject.checked).toBe(false);
    await click(eject);
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "eject_after_send",
      value: "on",
    });
  });

  it("leaves books as published until you choose otherwise", async () => {
    await tab("Kobo");
    const hyphenation = select("Hyphenation");
    expect(hyphenation.value).toBe("book");
    await change(hyphenation, "off");
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "kepub_hyphenation",
      value: "off",
    });
    const punctuation = labelled("Smarten punctuation");
    expect(punctuation.checked).toBe(false);
    await click(punctuation);
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "kepub_smart_punctuation",
      value: "on",
    });
    expect(labelled("Add full-screen reading fixes").checked).toBe(false);
  });

  it("keeps a reading layout that is off until you choose it", async () => {
    await tab("Kobo");
    expect(labelled("Set this layout on new books").checked).toBe(false);
    const font = select("Font");
    expect(font.value).toBe("");
    await change(font, "Georgia");
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "kobo_layout_font",
      value: "Georgia",
    });
  });

  it("watches a folder only once you choose one", async () => {
    await tab("Library");
    expect(host.textContent).not.toContain("Move added files to the Trash");
    vi.mocked(open).mockResolvedValueOnce("/Users/me/Downloads");
    await click(button("Choose folder…"));
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "watch_folder",
      value: "/Users/me/Downloads",
    });
    expect(labelled("Move added files to the Trash").checked).toBe(false);
  });

  it("tunes comic pages and resets them to recommended", async () => {
    await tab("Comics");
    const reset = button("Using recommended settings");
    expect(reset.disabled).toBe(true);
    const separation = select("Colour separation");
    expect(separation.value).toBe("");
    await change(separation, "150");
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "comic_colour_separation",
      value: "150",
    });
    await click(labelled("Dither greys"));
    expect(calls("setting_set").at(-1)?.[1]).toEqual({
      key: "comic_dither",
      value: "off",
    });

    const before = calls("setting_set").length;
    await click(button("Reset to recommended"));
    const cleared = calls("setting_set")
      .slice(before)
      .map((call) => call[1]);
    expect(cleared).toEqual([
      { key: "comic_dither", value: null },
      { key: "comic_colour_separation", value: null },
    ]);
    expect(button("Using recommended settings").disabled).toBe(true);
    expect(separation.value).toBe("");
    expect(labelled("Dither greys").checked).toBe(true);
  });

  it("asks before keeping only the latest backup", async () => {
    await tab("Backups");
    expect(host.textContent).toContain("23.4 MB of 500 MB");
    vi.mocked(ask).mockResolvedValueOnce(false);
    await click(labelled("Only the latest"));
    expect(ask).toHaveBeenCalledOnce();
    expect(calls("backup_settings_set")).toHaveLength(0);

    vi.mocked(ask).mockResolvedValueOnce(true);
    await click(labelled("Only the latest"));
    expect(calls("backup_settings_set")[0][1]).toEqual({
      policy: { keep: "latest", max_bytes: 500_000_000 },
    });
    expect(host.textContent).toContain("2 MB of 500 MB");
  });

  it("changes the reader's appearance", async () => {
    await tab("Reader");
    await click(host.querySelector('[aria-label="Larger text"]')!);
    const saved = calls("reader_settings_set").at(-1)?.[1] as {
      settings: typeof DEFAULT_SETTINGS;
    };
    expect(saved.settings).toEqual({ ...DEFAULT_SETTINGS, fontSize: 110 });
    await click(button("Contrast"));
    expect(
      (calls("reader_settings_set").at(-1)?.[1] as typeof saved).settings.theme,
    ).toBe("contrast");
  });

  it("resets only after confirmation", async () => {
    await tab("Advanced");
    vi.mocked(ask).mockResolvedValueOnce(false);
    await click(button("Reset all settings…"));
    expect(calls("settings_reset")).toHaveLength(0);
    vi.mocked(ask).mockResolvedValueOnce(true);
    await click(button("Reset all settings…"));
    expect(calls("settings_reset")).toHaveLength(1);
  });

  it("remembers the open tab", async () => {
    await tab("Library");
    expect(localStorage.getItem("settings-tab")).toBe("library");
    expect(host.textContent).toContain("Review books when added");
  });

  it("uses macOS labels and shows the Kindle photo-import option", async () => {
    expect(host.textContent).toContain("Light or dark as your system is set.");
    expect(host.textContent).toContain(
      "Check for Updates… in the Parallax menu checks now.",
    );

    await tab("Library");
    expect(button("Show in Finder")).toBeTruthy();
    vi.mocked(open).mockResolvedValueOnce("/Users/me/Downloads");
    await click(button("Choose folder…"));
    expect(host.textContent).toContain("moves to the Trash.");
    expect(labelled("Move added files to the Trash")).toBeTruthy();

    await tab("Kindle");
    expect(host.textContent).toContain("It's kept in your Mac's keychain.");
    expect(labelled("Free your Kindle from photo import")).toBeTruthy();

    await tab("Backups");
    expect(button("Show in Finder")).toBeTruthy();

    await tab("Advanced");
    expect(button("Show in Finder")).toBeTruthy();
  });

  it("uses Windows labels and hides the macOS-only Kindle option", async () => {
    await remountFor("windows");
    expect(host.textContent).toContain("Light or dark as your system is set.");
    expect(host.textContent).toContain(
      "Check for Updates… in the Help menu checks now.",
    );

    await tab("Library");
    expect(button("Show in File Explorer")).toBeTruthy();
    vi.mocked(open).mockResolvedValueOnce("C:\\Users\\me\\Downloads");
    await click(button("Choose folder…"));
    expect(host.textContent).toContain("moves to the Recycle Bin.");
    expect(labelled("Move added files to the Recycle Bin")).toBeTruthy();

    await tab("Kindle");
    expect(host.textContent).toContain(
      "It's kept in Windows Credential Manager.",
    );
    expect(host.textContent).not.toContain(
      "Free your Kindle from photo import",
    );

    await tab("Backups");
    expect(button("Show in File Explorer")).toBeTruthy();

    await tab("Advanced");
    expect(button("Show in File Explorer")).toBeTruthy();
  });

  it("uses Linux labels and hides the macOS-only Kindle option", async () => {
    await remountFor("linux");
    expect(host.textContent).toContain("Light or dark as your system is set.");
    expect(host.textContent).toContain(
      "Check for Updates… in the Help menu checks now.",
    );

    await tab("Library");
    expect(button("Open Folder")).toBeTruthy();
    vi.mocked(open).mockResolvedValueOnce("/home/me/Downloads");
    await click(button("Choose folder…"));
    expect(host.textContent).toContain("moves to the Trash.");
    expect(labelled("Move added files to the Trash")).toBeTruthy();

    await tab("Kindle");
    expect(host.textContent).toContain("It's kept in your system's keyring.");
    expect(host.textContent).not.toContain(
      "Free your Kindle from photo import",
    );

    await tab("Backups");
    expect(button("Open Folder")).toBeTruthy();

    await tab("Advanced");
    expect(button("Open Folder")).toBeTruthy();
  });

  it("hides Read aloud controls when speechSynthesis is unavailable", async () => {
    const had = "speechSynthesis" in window;
    const saved = window.speechSynthesis;
    if (had) {
      delete (window as { speechSynthesis?: SpeechSynthesis }).speechSynthesis;
    }
    try {
      await tab("Reader");
      expect(host.textContent).toContain(
        "Read aloud isn't available on this system.",
      );
      expect(host.querySelector("select")).toBeNull();

      Object.defineProperty(window, "speechSynthesis", {
        configurable: true,
        writable: true,
        value: {
          getVoices: () => [],
          addEventListener: vi.fn(),
          removeEventListener: vi.fn(),
        },
      });
      await remountFor("macos");
      await tab("Reader");
      expect(host.textContent).not.toContain(
        "Read aloud isn't available on this system.",
      );
      expect(select("Voice")).toBeTruthy();
      expect(select("Speed")).toBeTruthy();
    } finally {
      if (had) {
        Object.defineProperty(window, "speechSynthesis", {
          configurable: true,
          writable: true,
          value: saved,
        });
      } else {
        delete (window as { speechSynthesis?: SpeechSynthesis })
          .speechSynthesis;
      }
    }
  });
});
