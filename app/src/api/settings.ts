// Settings, and the backups they govern.
import type {
  BackupPolicy,
  EmailSettings,
  Folder,
  ReaderSettings,
  SettingChange,
  SettingKey,
  SettingValues,
} from "./bindings";
import { inTurn, onceSaved } from "./saves";
import { call, on } from "./ipc";

/** A setting as saved, or null for its default. A newer version may have saved
 * something not listed, so read anything you don't expect as the default. */
export type SettingValue<K extends SettingKey> = SettingValues[K] | null;
export type Settings = { [K in SettingKey]?: SettingValue<K> };
/** A setting and its new value: checking the key tells you the value's type. */
export type SettingUpdate = {
  [K in SettingKey]: { key: K; value: SettingValue<K> };
}[SettingKey];
/** The settings saved as free text or a number. */
export type TextSettingKey = {
  [K in SettingKey]: string extends SettingValues[K] ? K : never;
}[SettingKey];
/** The settings whose only values are `V`, not ones that also take others. */
export type SettingKeySaving<V extends string> = {
  [K in SettingKey]: [SettingValues[K]] extends [V] ? K : never;
}[SettingKey];

/** Every comic page setting; "Reset to recommended" clears them together.
 * Matches the `comic_` keys in crates/core/src/settings.rs. */
export const COMIC_PAGE_SETTINGS = [
  "comic_spreads",
  "comic_crop",
  "comic_autocontrast",
  "comic_upscale",
  "comic_dither",
  "comic_colour_separation",
  "comic_colour_contrast",
  "comic_midtone_darkening",
] as const satisfies readonly SettingKey[];
/** The settings a reading layout is made of; any set means there is one. */
export const KOBO_LAYOUT_PARTS = [
  "kobo_layout_font",
  "kobo_layout_size",
  "kobo_layout_line_height",
  "kobo_layout_margins",
  "kobo_layout_alignment",
] as const satisfies readonly SettingKey[];

// What the app answers is text; these say which text each key holds.
export const getSetting = <K extends SettingKey>(key: K) =>
  onceSaved(() => call("setting_get", { key }) as Promise<SettingValue<K>>);
// A key that could be several is checked only loosely; Rust refuses a bad value.
export const setSetting = <K extends SettingKey>(
  key: K,
  value: SettingValue<K>,
) => inTurn(() => call("setting_set", { key, value }));
export const allSettings = () =>
  onceSaved(() => call("settings_all") as Promise<Settings>);
/** Puts preferences back to their defaults; keeps the Google Books key. */
export const resetSettings = () => inTurn(() => call("settings_reset"));
/** Each setting change, from whichever window made it. */
export const onSettingChange = (handler: (change: SettingUpdate) => void) =>
  on("setting-changed", (change: SettingChange) =>
    handler(change as SettingUpdate),
  );

export const readerSettings = () =>
  onceSaved(() => call("reader_settings_get"));
export const setReaderSettings = (settings: ReaderSettings) =>
  inTurn(() => call("reader_settings_set", { settings }));
/** Reader appearance changes, including those made in a reader. */
export const onReaderSettingsChange = (
  handler: (settings: ReaderSettings) => void,
) => on("reader-settings-changed", handler);
export const kindleEmailSettings = () => call("kindle_email_settings");
/** `password`: a new one, "" to forget it, or undefined to keep it. */
export const setKindleEmailSettings = (
  settings: EmailSettings,
  password?: string,
) =>
  call("kindle_email_settings_set", {
    update: { ...settings, password: password ?? null },
  });
export const backupSettings = () => call("backup_settings");
/** Saves the policy and applies it at once. */
export const setBackupSettings = (policy: BackupPolicy) =>
  call("backup_settings_set", { policy });
export const deleteAllBackups = () => call("backup_delete_all");
export const showFolder = (folder: Folder) => call("show_folder", { folder });
