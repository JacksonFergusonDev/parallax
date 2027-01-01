// @ts-expect-error Node types are not part of the browser application.
import { readFileSync, readdirSync } from "node:fs";

/** app/src, which every path below is relative to. */
export const sourceRoot = new URL("../", import.meta.url);

/** Every file under app/src. */
export const sourceFiles = (
  readdirSync(sourceRoot, { recursive: true }) as string[]
).map((path) => path.replaceAll("\\", "/"));

/** Every stylesheet under app/src by path, found rather than listed so that a
 * new one is checked too. */
export const stylesheets: Record<string, string> = Object.fromEntries(
  sourceFiles
    .filter((path) => path.endsWith(".css"))
    .map((path) => [path, readFileSync(new URL(path, sourceRoot), "utf8")]),
);

/** The stylesheets of ours that one imports, in order. */
export const importsOf = (path: string): string[] =>
  [...stylesheets[path].matchAll(/^@import "(\.[^"]+)";$/gm)].map(([, to]) =>
    new URL(to, new URL(path, sourceRoot)).href.slice(sourceRoot.href.length),
  );

/** What the main window loads from styles.css, in cascade order. */
export const mainStyles = importsOf("styles.css")
  .map((path) => stylesheets[path])
  .join("\n");
