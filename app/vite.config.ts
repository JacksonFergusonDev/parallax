import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";
// @ts-expect-error type error without @types/node package
import { fileURLToPath } from "node:url";
const host = process.env.TAURI_DEV_HOST;
const DEFAULT_PORT = 1420;
const port = Number(process.env.PARALLAX_DEV_PORT) || DEFAULT_PORT;

const root = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// The dev server needs a socket for reloads, which a built reader never gets.
// It also serves fonts as files, which a build embeds (see assetsInlineLimit).
const readerDevPolicy = {
  name: "reader-dev-policy",
  apply: "serve" as const,
  transformIndexHtml: (html: string) =>
    html
      .replace(
        "connect-src ipc: http://ipc.localhost",
        `connect-src ipc: http://ipc.localhost ws://localhost:${port} http://localhost:${port}`,
      )
      .replace("font-src blob: data:", "font-src 'self' blob: data:"),
};

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react(), readerDevPolicy],

  resolve: {
    alias: [
      { find: "foliate-js", replacement: root("../vendor/foliate-js") },
      // The vendored engine sits outside app/, so it can't find node_modules.
      {
        find: "construct-style-sheets-polyfill",
        replacement: root("node_modules/construct-style-sheets-polyfill"),
      },
      // Formats the reader doesn't open; see vendor/foliate-js/VENDORED.md.
      {
        find: /^\.\/(comic-book|fb2|mobi|pdf|vendor\/zip|vendor\/fflate)\.js$/,
        replacement: root("src/reader/unsupportedFormat.ts"),
      },
    ],
  },

  build: {
    // The reader's engine uses top-level await and private fields.
    target: "esnext",
    // Book frames inherit the reader's CSP, so it can't allow 'self' fonts
    // without letting books load app files. Embedded as data: URLs, the UI
    // fonts load under the policy it already has.
    assetsInlineLimit: (file: string) =>
      /\/house-style\/fonts\/[^/]+\.woff2$/.test(file) ? true : undefined,
    rollupOptions: {
      input: [
        root("index.html"),
        root("reader.html"),
        root("settings.html"),
        root("about.html"),
      ],
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // Vite locks each cache directory to one dev server.
  cacheDir:
    port === DEFAULT_PORT
      ? "node_modules/.vite"
      : `node_modules/.vite-port-${port}`,
  // 2. Tauri and Vite must agree on the port; fail if it becomes occupied
  server: {
    port,
    strictPort: true,
    host: host || false,
    fs: { allow: [root("..")] },
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: port + 1,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
