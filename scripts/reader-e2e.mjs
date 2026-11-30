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
  PARALLAX_DATA_DIR: dataDir,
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
function searchFor(text, sections = [], { diagnose = false } = {}) {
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
    const trace = [];
    if (${JSON.stringify(diagnose)}) {
      const t0 = performance.now();
      const box = book.renderer.shadowRoot?.getElementById('container');
      book.addEventListener('relocate', ({ detail }) => {
        trace.push({
          ms: Math.round(performance.now() - t0),
          sec: detail.section?.current,
          frac: detail.fraction,
          cfi: detail.cfi,
          sl: box?.scrollLeft,
          sw: box?.scrollWidth,
          cw: box?.clientWidth,
        });
      });
    }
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
    if (${JSON.stringify(diagnose)}) {
      await new Promise((resolve) => setTimeout(resolve, 1000));
      const stored = await window.__TAURI_INTERNALS__.invoke('reader_book');
      const expectedHref = book.book.sections[target]?.id;
      if (stored.position?.href !== expectedHref || book.lastLocation?.section?.current !== target) {
        const box = book.renderer.shadowRoot?.getElementById('container');
        const children = box ? [...box.children].map((el) => ({
          w: Math.round(el.getBoundingClientRect().width),
          h: Math.round(el.getBoundingClientRect().height),
        })) : [];
        const contents = (book.renderer.getContents?.() ?? []).map(({ index, doc }) => ({
          index,
          hasDoc: Boolean(doc),
          url: doc?.URL ?? null,
          text: doc?.body?.textContent?.trim()?.slice(0, 30) ?? null,
        }));
        throw new Error('DIAG ' + JSON.stringify({
          win: [window.innerWidth, window.innerHeight],
          cols: book.renderer.columnCount,
          target,
          expectedHref,
          storedPos: stored.position,
          lastSec: book.lastLocation?.section?.current,
          sl: box?.scrollLeft,
          sw: box?.scrollWidth,
          cw: box?.clientWidth,
          children,
          contents,
          trace,
        }));
      }
    }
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
  support = join(home, "support");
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
  const output = await read(ids.Hostile, searchFor("Last", [0, 1, 2], { diagnose: true }), searchEnv);
  assert.deepEqual(requests, [], "the book reached the network");
  assert.equal(readerSettings(), null, "a script in the book ran");
  assert.equal(query("SELECT id FROM books").length, 2, "a book was removed");
  // It was really shown: walking to the last section saved a position there.
  assert.equal(
    position(ids.Hostile)?.href,
    "c3.xhtml",
    `the reader did not save the final section: ${JSON.stringify(position(ids.Hostile))}\n${output}`,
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
