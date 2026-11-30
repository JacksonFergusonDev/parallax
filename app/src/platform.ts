/** Operating system detection and platform-native shortcut/label helpers. */

export type Platform = "macos" | "windows" | "linux";

let overridePlatform: Platform | null = null;

function detectPlatform(): Platform {
  if (typeof navigator === "undefined") return "macos";
  const ua =
    `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`.toLowerCase();
  if (ua.includes("mac") || ua.includes("darwin")) return "macos";
  if (ua.includes("win")) return "windows";
  return "linux";
}

export function getPlatform(): Platform {
  return overridePlatform ?? detectPlatform();
}

/** Override OS detection in unit tests; pass `null` to restore detection. */
export function setPlatformForTest(platform: Platform | null): void {
  overridePlatform = platform;
}

export function isMac(): boolean {
  return getPlatform() === "macos";
}

export function isWindows(): boolean {
  return getPlatform() === "windows";
}

export function isLinux(): boolean {
  return getPlatform() === "linux";
}

export interface ModifierEvent {
  metaKey: boolean;
  ctrlKey: boolean;
  altKey?: boolean;
}

/**
 * Whether the platform's primary shortcut modifier is pressed
 * (`Cmd` on macOS, `Ctrl` on Windows and Linux) without `Alt`/AltGr.
 */
export function isPrimaryMod(event: ModifierEvent): boolean {
  if (event.altKey) return false;
  return isMac()
    ? event.metaKey && !event.ctrlKey
    : event.ctrlKey && !event.metaKey;
}

/** Format a primary-modifier shortcut for display (`⌘F` vs `Ctrl+F`). */
export function shortcut(key: string): string {
  return isMac() ? `⌘${key}` : `Ctrl+${key}`;
}

/** Format an `aria-keyshortcuts` value for a primary-modifier shortcut. */
export function ariaShortcut(key: string): string {
  return isMac() ? `Meta+${key}` : `Control+${key}`;
}

/** Multi-select hint shown under book grids and lists. */
export function selectionHint(): string {
  const mod = isMac() ? "⌘" : "Ctrl";
  return `${mod}-click to select several · Shift-click for a range`;
}

/** Button label for opening an app folder in the system file manager. */
export function showInFileManagerLabel(): string {
  switch (getPlatform()) {
    case "macos":
      return "Show in Finder";
    case "windows":
      return "Show in File Explorer";
    case "linux":
      return "Open Folder";
  }
}

/** System bin name for moved files. */
export function trashName(): string {
  return isWindows() ? "Recycle Bin" : "Trash";
}

/** Where the OS stores the Send to Kindle SMTP password. */
export function credentialStoreName(): string {
  switch (getPlatform()) {
    case "macos":
      return "your Mac's keychain";
    case "windows":
      return "Windows Credential Manager";
    case "linux":
      return "your system's keyring";
  }
}

/** Menu that holds Check for Updates…. */
export function updateMenuName(): string {
  return isMac() ? "the Parallax menu" : "the Help menu";
}
