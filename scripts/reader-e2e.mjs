// Runs the reader, and the Settings window, in a real build of the app
// against books in tests/fixtures/reader, in an empty library under a
// temporary HOME. Run it with `just test-reader`. Windows open on screen
// while it runs.
//
// The hostile book's scripts save reader settings, which a reader window may
// do, so any script that runs leaves a mark. A control run with the reader's
// CSP loosened must leave that mark, or the test can't see anything.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const root = fileURLToPath(new URL("..", import.meta.url));
const fixtures = join(root, "tests/fixtures/reader");
const targetDir = resolve(root, process.env.CARGO_TARGET_DIR ?? "target/e2e");
const bin = join(targetDir, "debug");
const isWindows = process.platform === "win32";
const exe = (name) => join(bin, isWindows ? `${name}.exe` : name);
const appBin = exe("Parallax");
const cliBin = exe("parallax-cli");
/** The address hostile.epub sends requests to (see make_reader_fixtures.py). */
const BEACON_PORT = 8931;
const RUN_TIMEOUT_MS = 150_000;
const view = "document.querySelector('foliate-view')";
const shard = process.env.READER_E2E_SHARD;
assert.ok(
  shard === undefined || ["epub", "desktop"].includes(shard),
  `Unknown READER_E2E_SHARD: ${shard}`,
);

// Keep cases that share a library or Settings state together. Without a
// shard, just test-reader runs every case in its original order.
function scenario(group, name, runCase) {
  if (shard === undefined || shard === group) test(name, runCase);
}

function run(command, args, { env = {}, timeout = 600_000, shell = false } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      cwd: root,
      env: { ...process.env, ...env },
      shell,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let output = "";
    child.stdout.on("data", (d) => (output += d));
    child.stderr.on("data", (d) => (output += d));
    const timer = setTimeout(() => child.kill(), timeout);
    child.on("error", reject);
    child.on("close", (code) => {
      clearTimeout(timer);
      if (code === 0) resolve(output);
      else reject(new Error(`${command} ${args.join(" ")} exited ${code}\n${output}`));
    });
  });
}

let home;
let support;
let dataDir;
let requests = [];
let server;
const ids = {};

const appEnv = (extra = {}) => ({
  HOME: home,
  // Windows uses the roaming Known Folder, which APPDATA cannot redirect.
  PARALLAX_DATA_DIR: isWindows ? dataDir : "",
  XDG_DATA_HOME: support,
  XDG_CONFIG_HOME: join(home, "config"),
  XDG_CACHE_HOME: join(home, "cache"),
  APPDATA: support,
  LOCALAPPDATA: support,
  ...extra,
});

const libraryFile = () => join(dataDir, "library", "library.sqlite");

function query(sql, ...params) {
  const db = new DatabaseSync(libraryFile());
  try {
    return db.prepare(sql).all(...params);
  } finally {
    db.close();
  }
}

const setting = (key) =>
  query("SELECT value FROM settings WHERE key = ?", key)[0]?.value ?? null;
const readerSettings = () => setting("reader");
const position = (id) =>
  query("SELECT * FROM reader_positions WHERE book_id = ?", id)[0] ?? null;

/** Opens book `id` alone in a reader, runs `steps` in it, and waits for it to quit. */
function read(id, steps = [], env = {}) {
  return run(appBin, [], {
    timeout: RUN_TIMEOUT_MS,
    env: appEnv({
      PARALLAX_E2E_OPEN: String(id),
      PARALLAX_E2E_STEPS: steps.join("@@"),
      PARALLAX_E2E_SECS: "4",
      ...env,
    }),
  });
}

/** Opens the Settings window alone, runs `steps` in it, and waits for it to quit. */
function inSettings(steps) {
  return run(appBin, [], {
    timeout: RUN_TIMEOUT_MS,
    env: appEnv({
      PARALLAX_E2E_SETTINGS: "1",
      PARALLAX_E2E_STEPS: steps.join("@@"),
      PARALLAX_E2E_SECS: "2",
    }),
  });
}

/** A script that clicks the button or tab whose text is `text`. */
const clickText = (selector, text) =>
  `[...document.querySelectorAll(${JSON.stringify(selector)})]` +
  `.find((e) => e.textContent.trim() === ${JSON.stringify(text)}).click()`;

const everySection = [0, 1, 2, 3].map((i) => `${view}.goTo(${i})`);

// The reader can still be opening when the harness sends its first script.
// Wait for the footer to show a location, then wait for search to find a
// result before clicking. Opening, navigation and search share one budget.
// The script reports through location.hash, which the app watches (see
// e2e.rs), so it quits when the steps finish or fail instead of after a fixed
// sleep. The backstop only has to outlast a slow runner.
const SEARCH_WAIT_SECS = 60;
const SEARCH_BACKSTOP_SECS = 80;
const searchEnv = {
  PARALLAX_E2E_WAIT: "1",
  PARALLAX_E2E_SECS: String(SEARCH_BACKSTOP_SECS),
};
function searchFor(text, sections = []) {
  return [`void (async () => {
    const deadline = performance.now() + ${SEARCH_WAIT_SECS * 1000};
    async function waitFor(find, description) {
      while (performance.now() < deadline) {
        const result = find();
        if (result) return result;
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      const label = typeof description === 'function' ? description() : description;
      throw new Error('Timed out waiting for ' + label);
    }
    await waitFor(() => document.getElementById('progress')?.textContent, 'the reader');
    const book = ${view};
    for (const section of ${JSON.stringify(sections)}) await book.goTo(section);
    document.getElementById('find').click();
    document.getElementById('query').value = ${JSON.stringify(text)};
    document.querySelector('#search form').requestSubmit();
    const result = await waitFor(() => document.querySelector('#results button'), 'a search result');
    const target = book.resolveNavigation(result.dataset.cfi)?.index;
    result.click();
    await waitFor(
      () => target != null && book.lastLocation?.section?.current === target,
      () => 'search navigation to section ' + target + ' (at ' + book.lastLocation?.section?.current + ')',
    );
    location.hash = 'e2e-done';
  })().catch((error) => {
    location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
  })`];
}

before(async () => {
  // READER_E2E_NO_BUILD=1 reuses the last build, when only the test changed.
  if (!process.env.READER_E2E_NO_BUILD) {
    await run("pnpm", ["--dir", "app", "build"], { shell: isWindows });
    await run("cargo", [
      "build",
      "--locked",
      "-p", "parallax-app",
      "-p", "parallax-cli",
      "--features", "parallax-app/e2e",
      "--target-dir", targetDir,
    ]);
  }
  home = await mkdtemp(join(tmpdir(), "parallax-reader-e2e-"));
  support =
    process.platform === "darwin"
      ? join(home, "Library", "Application Support")
      : join(home, "support");
  dataDir = join(support, "dev.parallax.app");
  await Promise.all(
    [support, join(home, "config"), join(home, "cache")].map((dir) =>
      mkdir(dir, { recursive: true }),
    ),
  );
  await run(cliBin, [
    "library", "add",
    join(fixtures, "hostile.epub"),
    join(fixtures, "long.epub"),
  ], { env: appEnv() });
  const books = JSON.parse(
    await run(cliBin, ["--json", "library", "ls"], { env: appEnv() }),
  );
  for (const book of books) ids[book.title] = book.id;
  assert.ok(ids.Hostile && ids.Long, "fixtures weren't added");

  // The first desktop launch must still see a library created before the rename.
  await rename(dataDir, join(support, "dev.erc.companion"));

  if (shard !== "desktop") {
    server = createServer((request, response) => {
      requests.push(request.url);
      response.end();
    });
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(BEACON_PORT, "127.0.0.1", resolve);
    });
  }
});

after(async () => {
  server?.close();
  if (home) {
    await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
});

scenario("epub", "a hostile book runs no scripts and reaches no network", async () => {
  requests = [];
  // Search reads every section off screen as well as showing them, and lands
  // on the last one.
  await read(ids.Hostile, searchFor("Last", [0, 1, 2]), searchEnv);
  assert.deepEqual(requests, [], "the book reached the network");
  assert.equal(readerSettings(), null, "a script in the book ran");
  assert.equal(query("SELECT id FROM books").length, 2, "a book was removed");
  // It was really shown: walking to the last section saved a position there.
  assert.equal(position(ids.Hostile)?.href, "c3.xhtml", "the reader did not save the final section");
});

scenario("epub", "the reader's own font loads under its CSP", async () => {
  // load() rejects a face the CSP blocks, which would otherwise only fall back.
  await read(
    ids.Long,
    [
      `void (async () => {
        await Promise.all(['DM Sans', 'JetBrains Mono'].map(async (family) => {
          const faces = [...document.fonts].filter((f) => f.family.replace(/["']/g, '') === family);
          if (!faces.length) throw new Error(family + ' is not declared');
          await Promise.all(faces.map((f) => f.load().catch(() => {
            throw new Error(family + ' ' + f.weight + ' was blocked');
          })));
        }));
        location.hash = 'e2e-done';
      })().catch((error) => {
        location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "30" },
  );
});

scenario("epub", "control: with the CSP loosened, the same scripts are caught", async () => {
  requests = [];
  await read(ids.Hostile, everySection, { PARALLAX_E2E_LOOSE: "1" });
  assert.match(readerSettings() ?? "", /"fontSize":200/, "scripts ran but weren't seen");
  assert.ok(requests.some((url) => url.startsWith("/exec/")), "no script reached the network");
  // The ACL holds even when the CSP doesn't.
  assert.equal(query("SELECT id FROM books").length, 2, "a book was removed");
});

scenario("epub", "reopening returns to the same place after the text reflows", async () => {
  const db = new DatabaseSync(libraryFile());
  db.prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('reader', ?)").run(
    JSON.stringify({ fontSize: 120, theme: "sepia" }),
  );
  db.close();

  await read(ids.Long, Array(5).fill(`${view}.next()`));
  const left = position(ids.Long);
  assert.ok(left && left.fraction > 0, "turning pages saved nothing");

  await new Promise((resolve) => setTimeout(resolve, 1100));
  await read(ids.Long);
  const reopened = position(ids.Long);
  assert.notEqual(reopened.updated_at, left.updated_at, "reopening didn't save");
  assert.equal(reopened.cfi, left.cfi);
});

scenario("epub", "searching for a line goes to it", async () => {
  await read(ids.Long, searchFor("Paragraph 4.7."), searchEnv);
  const found = position(ids.Long);
  assert.equal(found?.href, "c3.xhtml", "search didn't go to chapter 4");
  // The saved place is the page shown, as a range of the body's children.
  // Paragraph 7 is child 8 after the heading, so step 16 in a CFI.
  const [, from, to] = found.cfi.match(/!\/4,\/(\d+)[^,]*,\/(\d+)/) ?? [];
  assert.ok(Number(from) <= 16 && 16 <= Number(to), `page ${found.cfi} doesn't show the line`);
});

scenario("epub", "opening at a passage keeps the saved place until you move on", async () => {
  const before = position(ids.Long);
  assert.ok(before, "no saved place to keep");
  const env = {
    PARALLAX_E2E_PLACE: JSON.stringify({ href: "c2.xhtml", quote: "Paragraph 3.5." }),
  };
  await new Promise((resolve) => setTimeout(resolve, 1100));
  await read(ids.Long, [], env);
  assert.deepEqual(position(ids.Long), before, "opening at a passage saved a place");

  await read(ids.Long, [`document.getElementById('next').click()`], env);
  assert.equal(position(ids.Long).href, "c2.xhtml", "turning from the passage saved nothing");
});

scenario("epub", "a highlight with a note is kept for its book", async () => {
  const page = `${view}.renderer.getContents()[0].doc`;
  await read(ids.Long, [
    // Select the first paragraph the way a mouse would, and let go.
    `const d = ${page}; const r = d.createRange();` +
      `r.selectNodeContents(d.querySelector('p'));` +
      `d.getSelection().removeAllRanges(); d.getSelection().addRange(r);` +
      `d.dispatchEvent(new PointerEvent('pointerup'))`,
    `document.getElementById('marker-note').click()`,
    `document.getElementById('note').value = 'Check this';` +
      `document.getElementById('note-form').requestSubmit()`,
  ]);
  const saved = query("SELECT * FROM reader_highlights WHERE book_id = ?", ids.Long);
  assert.equal(saved.length, 1, "no highlight was saved");
  assert.match(saved[0].text, /^Paragraph \d+\.\d+\./);
  assert.equal(saved[0].note, "Check this");
  assert.equal(saved[0].color, "yellow");
  assert.match(saved[0].cfi, /^epubcfi\(/);
  assert.equal(
    query("SELECT id FROM reader_highlights WHERE book_id = ?", ids.Hostile).length,
    0,
  );
});

scenario("epub", "offline dictionary defines inflected words without reaching the network", async () => {
  requests = [];
  await read(
    ids.Long,
    [
      `void (async () => {
        const deadline = performance.now() + 25000;
        async function waitFor(find, label) {
          while (performance.now() < deadline) {
            const val = find();
            if (val) return val;
            await new Promise((r) => setTimeout(r, 50));
          }
          throw new Error('Timed out waiting for ' + label);
        }
        await waitFor(() => document.getElementById('progress')?.textContent, 'the reader');
        const doc = await waitFor(() => ${view}?.renderer?.getContents?.()?.[0]?.doc, 'book frame');
        const p = await waitFor(() => doc.querySelector('p'), 'first paragraph');
        const textNode = p.firstChild;
        const idx = textNode.data.indexOf('repeats');
        if (idx < 0) throw new Error('expected word "repeats" in paragraph');
        const range = doc.createRange();
        range.setStart(textNode, idx);
        range.setEnd(textNode, idx + 'repeats'.length);
        doc.getSelection().removeAllRanges();
        doc.getSelection().addRange(range);
        doc.dispatchEvent(new PointerEvent('pointerup'));
        const defineBtn = await waitFor(
          () => {
            const b = document.getElementById('marker-define');
            return b && !b.hidden ? b : null;
          },
          'Define button',
        );
        defineBtn.click();
        await waitFor(
          () => {
            const dict = document.getElementById('dictionary');
            const def = document.querySelector('#dictionary-body .dictionary-def');
            return dict && !dict.hidden && def ? def : null;
          },
          'dictionary definition',
        );
        const word = document.getElementById('dictionary-word').textContent.trim();
        if (word !== 'repeat') throw new Error('expected lemma "repeat", got ' + word);
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        await waitFor(() => document.getElementById('dictionary').hidden, 'dictionary close');
        location.hash = 'e2e-done';
      })().catch((error) => {
        location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "35" },
  );
  assert.deepEqual(requests, [], "dictionary lookup reached the network");
});

scenario("epub", "footer shows chapter and book reading-time and remaining-page estimates", async () => {
  await read(
    ids.Long,
    [
      `void (async () => {
        const deadline = performance.now() + 25000;
        async function waitFor(find, label) {
          while (performance.now() < deadline) {
            const val = find();
            if (val) return val;
            await new Promise((r) => setTimeout(r, 50));
          }
          throw new Error('Timed out waiting for ' + label);
        }
        await waitFor(() => document.querySelector('#progress .progress-chapter')?.textContent, 'chapter estimate');
        const book = ${view};
        await book.goTo(0);
        await waitFor(() => book.lastLocation?.section?.current === 0, 'chapter 1');
        const initialChapter = document.querySelector('#progress .progress-chapter')?.textContent ?? '';
        const initialBook = document.querySelector('#progress .progress-book')?.textContent ?? '';
        const initialTitle = document.getElementById('progress')?.title ?? '';
        if (!/left in chapter/.test(initialChapter)) throw new Error('missing chapter time: ' + initialChapter);
        if (!/left in book/.test(initialBook)) throw new Error('missing book time: ' + initialBook);
        if (!/pages left in book/.test(initialTitle)) throw new Error('missing remaining pages tooltip: ' + initialTitle);

        // Turn several pages forward inside chapter 1 and verify chapter time updates immediately (no 1-page lag).
        for (let i = 0; i < 4; i++) {
          const prevCfi = book.lastLocation?.cfi;
          await book.next();
          await waitFor(() => book.lastLocation?.cfi && book.lastLocation.cfi !== prevCfi, 'page turn ' + i);
        }
        const midChapter = document.querySelector('#progress .progress-chapter')?.textContent ?? '';
        const midTitle = document.getElementById('progress')?.title ?? '';
        if (midChapter === initialChapter && midTitle === initialTitle) {
          throw new Error('chapter estimate did not update after turning pages: ' + midChapter + ' / ' + midTitle);
        }

        await book.goTo(4);
        await waitFor(() => book.lastLocation?.section?.current === 4, 'chapter 5');
        const laterBook = document.querySelector('#progress .progress-book')?.textContent ?? '';
        if (laterBook === initialBook) throw new Error('book reading time did not update on chapter navigation: ' + laterBook);
        location.hash = 'e2e-done';
      })().catch((error) => {
        location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "35" },
  );
});

scenario("epub", "keyboard highlight mode selects visible text on page 2+, extends and saves without a pointer", async () => {
  const beforeCount = query("SELECT id FROM reader_highlights WHERE book_id = ?", ids.Long).length;
  await read(
    ids.Long,
    [
      `void (async () => {
        const deadline = performance.now() + 25000;
        async function waitFor(find, label) {
          while (performance.now() < deadline) {
            const val = find();
            if (val) return val;
            await new Promise((r) => setTimeout(r, 50));
          }
          throw new Error('Timed out waiting for ' + label);
        }
        await waitFor(() => document.getElementById('progress')?.textContent, 'the reader');
        const book = ${view};
        await book.goTo(0);
        await waitFor(() => book.lastLocation?.section?.current === 0, 'chapter 1');
        // Turn forward two pages so page 1 ("Chapter 1", "Paragraph 1.1.") is off-screen.
        for (let i = 0; i < 2; i++) {
          const prevCfi = book.lastLocation?.cfi;
          await book.next();
          await waitFor(() => book.lastLocation?.cfi && book.lastLocation.cfi !== prevCfi, 'page turn ' + i);
        }
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'h', bubbles: true }));
        await waitFor(() => !document.getElementById('kb-highlight').hidden, 'keyboard highlight bar');
        const firstPreview = document.getElementById('kb-highlight-preview').textContent.trim();
        if (firstPreview.includes('Chapter 1') || firstPreview.includes('Paragraph 1.1.')) {
          throw new Error('keyboard highlight selected off-screen page 1 text: ' + firstPreview);
        }
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', shiftKey: true, bubbles: true }));
        window.dispatchEvent(new KeyboardEvent('keydown', { key: '2', bubbles: true }));
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
        await waitFor(() => document.getElementById('kb-highlight').hidden, 'keyboard highlight close');
        location.hash = 'e2e-done';
      })().catch((error) => {
        location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "35" },
  );
  const saved = query(
    "SELECT * FROM reader_highlights WHERE book_id = ? ORDER BY id DESC",
    ids.Long,
  );
  assert.equal(saved.length, beforeCount + 1, "keyboard highlight was not saved");
  assert.equal(saved[0].color, "green");
  assert.match(saved[0].cfi, /^epubcfi\(/);
  assert.ok(
    !saved[0].text.includes("Chapter 1") && !saved[0].text.includes("Paragraph 1.1."),
    `saved off-screen page 1 text: ${saved[0].text}`,
  );
  assert.ok(saved[0].text.length > 10, `unexpected keyboard highlight text: ${saved[0].text}`);
});

scenario("epub", "illustration lightbox opens, zooms, drag-pans without closing, and closes with Escape", async () => {
  const id = await addIllustratedEpub("Illustrated Test");
  await read(
    id,
    [
      `void (async () => {
        const deadline = performance.now() + 25000;
        async function waitFor(find, label) {
          while (performance.now() < deadline) {
            const val = find();
            if (val) return val;
            await new Promise((r) => setTimeout(r, 50));
          }
          throw new Error('Timed out waiting for ' + label);
        }
        await waitFor(() => document.getElementById('progress')?.textContent, 'the reader');
        const doc = await waitFor(() => ${view}?.renderer?.getContents?.()?.[0]?.doc, 'book frame');
        const img = await waitFor(() => {
          const el = doc.getElementById('map-img');
          return el && el.complete && el.naturalWidth > 0 ? el : null;
        }, 'illustration image');
        img.click();
        await waitFor(() => !document.getElementById('lightbox').hidden, 'lightbox open');
        const caption = document.getElementById('lightbox-caption').textContent.trim();
        if (caption !== 'Harbor approach map') throw new Error('unexpected caption: ' + caption);
        document.getElementById('lightbox-200').click();
        if (document.getElementById('lightbox-zoom-label').textContent.trim() !== '200%') {
          throw new Error('expected 200% zoom');
        }
        // Wait past the initial open click guard, then drag-pan the zoomed image and verify it stays open.
        await new Promise((r) => setTimeout(r, 350));
        const stage = document.getElementById('lightbox-stage');
        const lbImg = document.getElementById('lightbox-image');
        const rect = lbImg.getBoundingClientRect();
        const cx = rect.left + rect.width / 2;
        const cy = rect.top + rect.height / 2;
        lbImg.dispatchEvent(new PointerEvent('pointerdown', { pointerId: 1, button: 0, clientX: cx, clientY: cy, bubbles: true }));
        stage.dispatchEvent(new PointerEvent('pointermove', { pointerId: 1, button: 0, clientX: cx + 40, clientY: cy + 20, bubbles: true }));
        stage.dispatchEvent(new PointerEvent('pointerup', { pointerId: 1, button: 0, clientX: cx + 40, clientY: cy + 20, bubbles: true }));
        stage.dispatchEvent(new MouseEvent('click', { clientX: cx + 40, clientY: cy + 20, bubbles: true }));
        if (document.getElementById('lightbox').hidden) {
          throw new Error('dragging zoomed image closed the lightbox');
        }
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        await waitFor(() => document.getElementById('lightbox').hidden, 'lightbox close');
        location.hash = 'e2e-done';
      })().catch((error) => {
        location.hash = 'e2e-failed:' + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "35" },
  );
});

scenario("desktop", "the Settings window changes settings, and backups at once", async () => {
  await inSettings([
    // The window reopens on the tab it was last left on.
    clickText('[role="tab"]', "General"),
    clickText(".theme-option", "Sepia"),
    clickText('[role="tab"]', "Kobo"),
    `[...document.querySelectorAll("label")].find((l) =>` +
      ` l.textContent.includes("Apply grouping rules")).click()`,
    clickText('[role="tab"]', "Backups"),
    // React listens for a change event after the value is set natively.
    `const s = document.querySelector(".settings-pane select");` +
      `Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value")` +
      `.set.call(s, "none"); s.dispatchEvent(new Event("change", { bubbles: true }))`,
  ]);
  assert.equal(setting("theme"), "sepia");
  assert.equal(setting("kobo_rules"), "off");
  const policy = JSON.parse(
    await readFile(join(dataDir, "device-backups", "policy.json"), "utf8"),
  );
  assert.deepEqual(policy, { keep: "history", max_bytes: null });
});

scenario("desktop", "Settings reloads the saved theme and backup limit from the backend", async () => {
  await inSettings([
    clickText('[role="tab"]', "Backups"),
    `window.restoredBackupLimit = document.querySelector('.settings-pane select')?.value === 'none'`,
    clickText('[role="tab"]', "General"),
    `if (window.restoredBackupLimit && document.documentElement.dataset.theme === 'sepia') ` +
      clickText(".theme-option", "Dark"),
  ]);
  assert.equal(setting("theme"), "dark", "the saved theme or backup limit wasn't restored");
});

scenario("epub", "a reader on Auto shows the app's theme", async () => {
  const db = new DatabaseSync(libraryFile());
  db.prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('theme', 'sepia')").run();
  db.prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('reader', ?)").run(
    JSON.stringify({ fontSize: 100, theme: "auto" }),
  );
  db.close();
  // Only a sepia page makes the text larger, which saves the settings.
  await read(ids.Long, [
    `if (document.documentElement.dataset.theme === "sepia")` +
      ` document.getElementById("larger").click()`,
  ]);
  assert.match(readerSettings() ?? "", /"fontSize":110/, "the reader wasn't sepia");
});

scenario("desktop", "menu commands reach the reader in front", async () => {
  const db = new DatabaseSync(libraryFile());
  db.prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('reader', ?)").run(
    JSON.stringify({ fontSize: 100, theme: "light" }),
  );
  db.close();
  // View › Larger Text twice, then Book › Contents, which the last step waits
  // for before making the text larger once more.
  await read(
    ids.Long,
    [
      "menu:book.larger",
      "menu:book.larger",
      "menu:book.contents",
      `void (async () => {
        const deadline = performance.now() + 10000;
        while (document.getElementById("toc").hidden) {
          if (performance.now() > deadline) throw new Error("Book › Contents didn't open the contents");
          await new Promise((resolve) => setTimeout(resolve, 50));
        }
        document.getElementById("larger").click();
        location.hash = "e2e-done";
      })().catch((error) => {
        location.hash = "e2e-failed:" + encodeURIComponent(error?.message ?? String(error));
      })`,
    ],
    { PARALLAX_E2E_WAIT: "1", PARALLAX_E2E_SECS: "30" },
  );
  assert.match(readerSettings() ?? "", /"fontSize":135/, "the menu didn't reach the reader");
});

/** Packs `{ name, data }` entries into a stored (uncompressed) ZIP buffer. */
function storeZip(entries) {
  const localParts = [];
  const centralParts = [];
  let offset = 0;

  for (const { name, data } of entries) {
    const nameBuf = Buffer.from(name, "utf8");
    const checksum = crc32(data);
    const size = data.length;

    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(0, 8);
    local.writeUInt32LE(checksum, 14);
    local.writeUInt32LE(size, 18);
    local.writeUInt32LE(size, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    localParts.push(local, nameBuf, data);

    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(0, 10);
    central.writeUInt32LE(checksum, 16);
    central.writeUInt32LE(size, 20);
    central.writeUInt32LE(size, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt32LE(offset, 42);
    centralParts.push(central, nameBuf);

    offset += local.length + nameBuf.length + size;
  }

  const centralDir = Buffer.concat(centralParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(centralDir.length, 12);
  eocd.writeUInt32LE(offset, 16);

  return Buffer.concat([...localParts, centralDir, eocd]);
}

/** Creates a tiny illustrated EPUB fixture with a PNG figure for lightbox tests. */
async function addIllustratedEpub(title) {
  const dir = await mkdtemp(join(home, "illustrated-"));
  const archive = join(dir, `${title}.epub`);
  const width = 240;
  const height = 160;
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const size = Buffer.alloc(4);
    size.writeUInt32BE(data.length);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  const raster = Buffer.alloc((width + 1) * height, 120);
  for (let y = 0; y < height; y++) raster[y * (width + 1)] = 0;
  const png = Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raster)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
  const entries = [
    { name: "mimetype", data: Buffer.from("application/epub+zip", "utf8") },
    {
      name: "META-INF/container.xml",
      data: Buffer.from(
        '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>',
        "utf8",
      ),
    },
    {
      name: "book.opf",
      data: Buffer.from(
        `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">illustrated</dc:identifier><dc:title>${title}</dc:title><dc:language>en</dc:language></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c0" href="c0.xhtml" media-type="application/xhtml+xml"/><item id="map" href="map.png" media-type="image/png"/></manifest><spine><itemref idref="c0"/></spine></package>`,
        "utf8",
      ),
    },
    {
      name: "nav.xhtml",
      data: Buffer.from(
        '<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol><li><a href="c0.xhtml">Maps</a></li></ol></nav></body></html>',
        "utf8",
      ),
    },
    {
      name: "c0.xhtml",
      data: Buffer.from(
        '<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Maps</title></head><body><h1>Maps</h1><figure><img id="map-img" src="map.png" alt="Harbor map" width="240" height="160"/><figcaption>Harbor approach map</figcaption></figure><p>Inspect this map in the viewer.</p></body></html>',
        "utf8",
      ),
    },
    { name: "map.png", data: png },
  ];
  await writeFile(archive, storeZip(entries));
  await run(cliBin, ["library", "add", archive], { env: appEnv() });
  return query("SELECT id FROM books WHERE title = ?", title)[0].id;
}

/** Creates a tiny raster-only fixture without checking generated books into Git. */
async function addComic(title, direction) {
  const dir = await mkdtemp(join(home, "comic-"));
  const archive = join(dir, `${title}.cbz`);
  const width = 40;
  const height = 60;
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const size = Buffer.alloc(4);
    size.writeUInt32BE(data.length);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  const entries = [];
  for (let i = 0; i < 6; i++) {
    const raster = Buffer.alloc((width + 1) * height, 30 + 30 * i);
    for (let y = 0; y < height; y++) raster[y * (width + 1)] = 0;
    entries.push({
      name: `page${i}.png`,
      data: Buffer.concat([
        Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
        chunk("IHDR", header),
        chunk("IDAT", deflateSync(raster)),
        chunk("IEND", Buffer.alloc(0)),
      ]),
    });
  }
  entries.push({
    name: "ComicInfo.xml",
    data: Buffer.from(
      `<ComicInfo><Title>${title}</Title><Manga>${direction === "rtl" ? "YesAndRightToLeft" : "No"}</Manga><Pages><Page Image="3" Bookmark="The next chapter"/></Pages></ComicInfo>`,
      "utf8",
    ),
  });
  await writeFile(archive, storeZip(entries));
  await run(cliBin, ["library", "add", archive], { env: appEnv() });
  return query("SELECT id FROM books WHERE title = ?", title)[0].id;
}

const atComicPage = (page, action = "") =>
  `if (document.getElementById('slider').value === '${page}' && document.querySelector('.comic-page img')?.naturalWidth) { ${action} }`;
const arrow = (key) =>
  `window.dispatchEvent(new KeyboardEvent('keydown', {key: '${key}'}));`;
const setComicPage = (page) =>
  `document.getElementById('slider').value = '${page}'; document.getElementById('slider').dispatchEvent(new Event('change'));`;

scenario("desktop", "comic reader turns in RTL, saves bookmarks and resumes the last page", async () => {
  const id = await addComic("Reader comic RTL", "rtl");
  await read(id, [
    atComicPage(0, arrow("ArrowLeft")),
    atComicPage(1, `document.getElementById('comic-bookmark').click(); ${arrow("ArrowRight")}`),
    atComicPage(0, setComicPage(4)),
  ]);
  assert.equal(position(id)?.href, "comic-page/4");
  assert.equal(query("SELECT href FROM reader_highlights WHERE book_id = ?", id)[0]?.href, "comic-page/1");
  await read(id, [
    atComicPage(4, "document.getElementById('contents').click();"),
    `document.querySelector('#toc:not([hidden]) [aria-label="Bookmarks"] button')?.click()`,
  ]);
  assert.equal(position(id)?.href, "comic-page/1");
  await read(id, [
    atComicPage(1, "document.getElementById('contents').click();"),
    `document.querySelector('#toc:not([hidden]) [aria-label="Chapters"] button')?.click()`,
  ]);
  assert.equal(position(id)?.href, "comic-page/3");
});

scenario("desktop", "comic reader turns in LTR and switches to vertical scroll", async () => {
  const id = await addComic("Reader comic LTR", "ltr");
  await read(id, [
    atComicPage(0, arrow("ArrowRight")),
    atComicPage(1, `${arrow("ArrowLeft")}`),
    atComicPage(0, `const layout = document.getElementById('comic-layout'); layout.value = 'scroll'; layout.dispatchEvent(new Event('change'));`),
    `if (document.querySelector('#book.comic-scroll')) { ${setComicPage(3)} }`,
  ]);
  assert.equal(position(id)?.href, "comic-page/3");
});
