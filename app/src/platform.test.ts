import { afterEach, describe, expect, it } from "vitest";
import {
  ariaShortcut,
  credentialStoreName,
  isMac,
  isPrimaryMod,
  isWindows,
  platformFrom,
  selectionHint,
  setPlatformForTest,
  shortcut,
  showInFileManagerLabel,
  trashName,
  updateMenuName,
} from "./platform";

afterEach(() => {
  setPlatformForTest(null);
});

describe("platform helpers", () => {
  it("formats macOS shortcuts and labels", () => {
    setPlatformForTest("macos");
    expect(isMac()).toBe(true);
    expect(isWindows()).toBe(false);
    expect(shortcut("F")).toBe("⌘F");
    expect(ariaShortcut("Period")).toBe("Meta+Period");
    expect(selectionHint()).toContain("⌘-click");
    expect(showInFileManagerLabel()).toBe("Show in Finder");
    expect(trashName()).toBe("Trash");
    expect(credentialStoreName()).toContain("keychain");
    expect(updateMenuName()).toBe("the Parallax menu");
    expect(isPrimaryMod({ metaKey: true, ctrlKey: false, altKey: false })).toBe(
      true,
    );
    expect(isPrimaryMod({ metaKey: false, ctrlKey: true, altKey: false })).toBe(
      false,
    );
  });

  it("formats Windows shortcuts and labels and ignores AltGr", () => {
    setPlatformForTest("windows");
    expect(isMac()).toBe(false);
    expect(isWindows()).toBe(true);
    expect(shortcut("F")).toBe("Ctrl+F");
    expect(ariaShortcut("Period")).toBe("Control+Period");
    expect(selectionHint()).toContain("Ctrl-click");
    expect(showInFileManagerLabel()).toBe("Show in File Explorer");
    expect(trashName()).toBe("Recycle Bin");
    expect(credentialStoreName()).toBe("Windows Credential Manager");
    expect(updateMenuName()).toBe("the Help menu");
    expect(isPrimaryMod({ metaKey: false, ctrlKey: true, altKey: false })).toBe(
      true,
    );
    expect(isPrimaryMod({ metaKey: true, ctrlKey: false, altKey: false })).toBe(
      false,
    );
    expect(isPrimaryMod({ metaKey: false, ctrlKey: true, altKey: true })).toBe(
      false,
    );
  });

  it("formats Linux shortcuts and labels", () => {
    setPlatformForTest("linux");
    expect(shortcut(",")).toBe("Ctrl+,");
    expect(showInFileManagerLabel()).toBe("Open Folder");
    expect(trashName()).toBe("Trash");
    expect(credentialStoreName()).toContain("keyring");
    expect(updateMenuName()).toBe("the Help menu");
  });
});

describe("platformFrom", () => {
  it("trusts navigator.platform over the user agent", () => {
    const macUa =
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
    expect(platformFrom("MacIntel", macUa)).toBe("macos");
    expect(platformFrom("Linux x86_64", macUa)).toBe("linux");
    expect(
      platformFrom("Win32", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
    ).toBe("windows");
  });

  it("falls back to the user agent and does not match words containing win", () => {
    expect(platformFrom("", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe(
      "windows",
    );
    expect(
      platformFrom("", "Mozilla/5.0 (X11; Linux aarch64) Darwinia/1"),
    ).toBe("linux");
    expect(platformFrom(undefined, "Twin Peaks")).toBe("linux");
  });
});
