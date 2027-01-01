// Settings that came with a library exported from Parallax.
import { ask } from "@tauri-apps/plugin-dialog";
import { applyArchiveSettings, archiveSettings } from "../api/exports";
import type { Notice } from "./notice";

/** Asks whether to use the settings in the first archive exported from
 * Parallax that carries them. Nothing changes unless you say so. Returns what
 * came of it, if anything. */
export async function offerArchiveSettings(
  paths: string[],
): Promise<Notice | null> {
  for (const path of paths.filter((p) => /\.zip$/i.test(p))) {
    const count = await archiveSettings(path).catch(() => 0);
    if (count === 0) continue;
    const use = await ask(
      "Using them replaces your theme, Kobo, comic and reader settings with the ones in the file. Your passwords and keys stay as they are.",
      {
        title: "Use the settings in this file?",
        kind: "info",
        okLabel: "Use Settings",
        cancelLabel: "Keep Mine",
      },
    );
    if (!use) return null;
    try {
      const used = await applyArchiveSettings(path);
      return {
        kind: "info",
        text: `Using ${used === 1 ? "1 setting" : `${used} settings`} from the file.`,
      };
    } catch (e) {
      return { kind: "error", text: String(e) };
    }
  }
  return null;
}
