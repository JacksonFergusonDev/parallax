// Times the library window on synthetic libraries in the browser mock:
// `just bench-ui`. Builds the frontend as it ships (with the mock left in),
// serves it, and drives it with Playwright's WebKit, the engine the macOS app
// uses. Playwright comes from site/, which already depends on it.
//
// Times are from an input event to the next frame after React has drawn, so
// about 16 ms is the floor.
//
//   node scripts/bench-ui.mjs [--samples 3] [--dist dir] [--port N] [sizes...]
//
// --json writes every sample too, for scripts/bench-compare.mjs.
// --samples repeats every size and reports the median (min to max). --dist
// times a frontend already built with VITE_MOCK=1, to compare two versions.
import { execFileSync, spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = fileURLToPath(new URL("..", import.meta.url));
const app = join(root, "app");
const playwright = createRequire(join(root, "site/package.json"))("playwright");
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    port: { type: "string", default: "1521" },
    browser: { type: "string", default: "webkit" },
    samples: { type: "string", default: "1" },
    dist: { type: "string" },
    json: { type: "string" },
  },
});
const sizes = positionals.length
  ? positionals.map(Number)
  : [1000, 10000, 25000];
const vite = join(app, "node_modules/vite/bin/vite.js");

const out =
  values.dist ?? (await mkdtemp(join(tmpdir(), "parallax-bench-ui-")));
if (!values.dist) {
  execFileSync(
    process.execPath,
    [vite, "build", "--outDir", out, "--emptyOutDir"],
    {
      cwd: app,
      env: { ...process.env, VITE_MOCK: "1" },
      stdio: ["ignore", "ignore", "inherit"],
    },
  );
}
const server = spawn(
  process.execPath,
  [
    vite,
    "preview",
    "--outDir",
    out,
    "--port",
    values.port,
    "--strictPort",
    "--bypass-lock",
  ],
  { cwd: app, stdio: ["ignore", "pipe", "inherit"] },
);
await new Promise((resolve, reject) => {
  server.stdout.on("data", (d) => String(d).includes(values.port) && resolve());
  server.on("exit", (code) =>
    reject(new Error(`vite preview exited with ${code}`)),
  );
});

// Runs in the page: helpers that act as a person would and time the result.
function helpers() {
  const frame = () =>
    new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
  const panel = () => document.querySelector('[role="tabpanel"]:not([hidden])');
  const set = (el, value, type) => {
    const proto = Object.getPrototypeOf(el);
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, value);
    el.dispatchEvent(new Event(type, { bubbles: true }));
  };
  window.bench = {
    frame,
    panel,
    async time(act) {
      await frame();
      const start = performance.now();
      act();
      // Force layout, so its cost counts even if no frame follows.
      document.body.offsetHeight;
      await frame();
      return performance.now() - start;
    },
    search: (text) => set(document.querySelector(".search"), text, "input"),
    select: (label, value) =>
      set(
        document.querySelector(`select[aria-label="${label}"]`),
        value,
        "change",
      ),
    button: (text) =>
      [...document.querySelectorAll("button")].find(
        (b) => b.textContent.trim().startsWith(text) && b.offsetParent,
      ),
    items: () => panel().querySelectorAll(".card, .list-row:not(.header)"),
    key: (key, mod = false) => {
      const mac = navigator.platform.startsWith("Mac");
      window.dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          bubbles: true,
          metaKey: mod && mac,
          ctrlKey: mod && !mac,
        }),
      );
    },
  };
}

const rows = new Map();
const record = (name, size, value) => {
  if (!rows.has(name)) rows.set(name, new Map());
  const bySize = rows.get(name);
  if (!bySize.has(size)) bySize.set(size, []);
  bySize.get(size).push(value);
};
/** Times are numbers; counts are already strings, the same every run. */
const show = (samples = []) => {
  if (typeof samples[0] !== "number") return samples[0] ?? "-";
  const sorted = [...samples].sort((a, b) => a - b);
  const n = (v) => Math.round(v).toLocaleString("en-US");
  const median = `${n(sorted[Math.floor(sorted.length / 2)])} ms`;
  return sorted.length === 1
    ? median
    : `${median} (${n(sorted[0])}–${n(sorted.at(-1))})`;
};
const ms = (v) => v;

let browser;
try {
  // BENCH_BROWSER_PATH uses a browser you already have, when it isn't the
  // build this Playwright release expects.
  browser = await playwright[values.browser].launch({
    executablePath: process.env.BENCH_BROWSER_PATH || undefined,
  });
  const runs = Array.from(
    { length: Number(values.samples) },
    () => sizes,
  ).flat();
  for (const size of runs) {
    const page = await browser.newPage({
      viewport: { width: 1280, height: 900 },
    });
    await page.addInitScript(helpers);
    await page.addInitScript(() => {
      new MutationObserver((_, observer) => {
        if (!document.querySelector(".card")) return;
        observer.disconnect();
        requestAnimationFrame(() =>
          setTimeout(() => (window.firstCards = performance.now())),
        );
      }).observe(document, { childList: true, subtree: true });
    });
    const url = `http://localhost:${values.port}/?books=${size}`;
    await page.goto(`${url}&kobo=none`);
    await page.waitForFunction(() => window.firstCards, null, {
      timeout: 180_000,
    });
    const measure = async (name, act) =>
      record(
        name,
        size,
        ms(await page.evaluate(`bench.time(() => { ${act} })`)),
      );
    const counts = async (when) => {
      const { nodes, cards } = await page.evaluate(() => ({
        nodes: document.getElementsByTagName("*").length,
        cards: bench.items().length,
      }));
      record(`DOM elements, ${when}`, size, nodes.toLocaleString("en-US"));
      record(
        `cards or rows rendered, ${when}`,
        size,
        cards.toLocaleString("en-US"),
      );
    };
    record(
      "first render of the grid",
      size,
      ms(
        await page.evaluate(
          () =>
            window.firstCards -
            performance.getEntriesByName("synthetic-library")[0].startTime,
        ),
      ),
    );
    await page.waitForTimeout(1000);
    await counts("grid");
    await measure("type in search: first letter", `bench.search("s")`);
    await measure("type in search: third letter", `bench.search("sil")`);
    await measure("clear the search", `bench.search("")`);
    await measure(
      "filter by genre",
      `bench.select("Filter by genre", "Fantasy")`,
    );
    await measure(
      "clear the genre filter",
      `bench.select("Filter by genre", "")`,
    );
    await measure("sort by author", `bench.select("Sort by", "author")`);
    await measure(
      "reverse the sort",
      `bench.panel().querySelector(".sort-dir").click()`,
    );
    await measure("back to the default order", `bench.select("Sort by", "")`);
    await measure("select a book", `bench.items()[2].click()`);
    await measure(
      "shift-click to extend the selection",
      `bench.items()[11].dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }))`,
    );
    await measure("clear the selection", `bench.key("Escape")`);
    await measure("select all", `bench.key("a", true)`);
    await measure("clear after select all", `bench.key("Escape")`);
    await measure("switch to Reading", `bench.button("Reading").click()`);
    await measure("switch back to Library", `bench.button("Library").click()`);
    const scroll = await page.evaluate(async () => {
      const el = bench.panel().querySelector(".scroll");
      const times = [];
      const max = el.scrollHeight - el.clientHeight;
      for (let i = 1; i <= 40; i++) {
        times.push(
          await bench.time(() => (el.scrollTop = (i * 600) % (max + 1))),
        );
      }
      const jump = await bench.time(() => (el.scrollTop = max));
      el.scrollTop = 0;
      times.sort((a, b) => a - b);
      return { median: times[20], worst: times.at(-1), jump };
    });
    record("scroll 600 px: median frame", size, ms(scroll.median));
    record("scroll 600 px: worst frame", size, ms(scroll.worst));
    record("jump to the end", size, ms(scroll.jump));
    await measure("group by series", `bench.button("Group by series").click()`);
    await measure("ungroup", `bench.button("Group by series").click()`);
    await measure("switch to list view", `bench.button("List").click()`);
    await counts("list");
    await measure("select a row", `bench.items()[2].click()`);
    await measure("search in list view", `bench.search("sil")`);
    await page.close();

    // Half the library on a connected Kobo.
    const kobo = await browser.newPage({
      viewport: { width: 1280, height: 900 },
    });
    await kobo.addInitScript(helpers);
    await kobo.goto(`${url}&onkobo=${size / 2}`);
    await kobo
      .getByRole("tab", { name: "On Kobo" })
      .waitFor({ timeout: 180_000 });
    await kobo.waitForFunction(
      () => document.querySelector('[aria-label="On Kobo"] .card'),
      null,
      { timeout: 180_000 },
    );
    await kobo.waitForTimeout(2000);
    const on = async (name, act) =>
      record(
        name,
        size,
        ms(await kobo.evaluate(`bench.time(() => { ${act} })`)),
      );
    await on("switch to On Kobo", `bench.button("On Kobo").click()`);
    record(
      "cards rendered on On Kobo",
      size,
      (await kobo.evaluate(() => bench.items().length)).toLocaleString("en-US"),
    );
    await on("select a book on On Kobo", `bench.items()[2].click()`);
    await on("select all on On Kobo", `bench.key("a", true)`);
    await on("search on On Kobo", `bench.search("sil")`);
    await kobo.close();
  }
} finally {
  await browser?.close();
  server.kill();
  if (!values.dist) await rm(out, { recursive: true, force: true });
}

if (values.json) {
  const data = [...rows].map(([name, bySize]) => [
    name,
    Object.fromEntries(bySize),
  ]);
  await writeFile(values.json, JSON.stringify(data));
}

console.log(
  `| Measure | ${sizes.map((s) => s.toLocaleString("en-US")).join(" | ")} |`,
);
console.log(`| --- |${" ---: |".repeat(sizes.length)}`);
for (const [name, bySize] of rows)
  console.log(
    `| ${name} | ${sizes.map((s) => show(bySize.get(s))).join(" | ")} |`,
  );
