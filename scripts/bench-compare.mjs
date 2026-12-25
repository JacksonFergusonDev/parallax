// Before and after figures for engineering/benchmarks/large-libraries.md.
//
//   just bench-compare prepare          builds both versions (busy is fine)
//   just bench-compare run              only measures (leave the machine idle)
//
// `prepare` builds the base commit (ce22211, or --base) and the working tree.
// The base gets this tree's benchmark harness: the synthetic generator, the
// mock flags, and the per-book lookups the app used to list the library with.
// `run` discards a warm-up round, then alternates before and after, and writes
// target/bench/results.md with the median and spread of each figure and the
// machine's load as it went. `run` refuses builds that no longer match the
// tree: `prepare` notes the commit and any uncommitted changes. Set BENCH_BROWSER_PATH as for bench-ui.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFile,
  mkdir,
  readFile,
  readdir,
  rm,
  symlink,
  utimes,
  writeFile,
} from "node:fs/promises";
import { cpus, loadavg, release } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = fileURLToPath(new URL("..", import.meta.url));
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    base: { type: "string", default: "ce22211" },
    samples: { type: "string", default: "5" },
    port: { type: "string", default: "1521" },
  },
});
const sizes = [1000, 10000, 25000];
// Its own target folder, whatever Cargo's configuration says elsewhere.
const target = join(root, "target");
const bench = join(target, "bench");
const base = join(bench, "base");
const bin = (side) =>
  join(bench, "bin", `${side}${process.platform === "win32" ? ".exe" : ""}`);
const env = { ...process.env, CARGO_TARGET_DIR: target };

const run = (command, args, options = {}) =>
  execFileSync(command, args, { env, stdio: "inherit", cwd: root, ...options });

/** Both sources build into one target folder, where Cargo can take one's
 * crates for the other's, so the workspace's own are built afresh. */
function clean(tree) {
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
      cwd: tree,
      env,
    }),
  );
  const packages = metadata.packages.flatMap((p) => ["-p", p.name]);
  run("cargo", ["clean", "--release", ...packages], { cwd: tree });
}

async function buildRust(side, tree) {
  clean(tree);
  run(
    "cargo",
    [
      "build",
      "--locked",
      "--release",
      "-p",
      "parallax-core",
      "--example",
      "large_library",
    ],
    { cwd: tree },
  );
  const exe =
    process.platform === "win32" ? "large_library.exe" : "large_library";
  await copyFile(join(target, "release/examples", exe), bin(side));
}

function buildUi(side, tree) {
  const vite = join(root, "app/node_modules/vite/bin/vite.js");
  run(
    process.execPath,
    [vite, "build", "--outDir", join(bench, `dist-${side}`), "--emptyOutDir"],
    {
      cwd: join(tree, "app"),
      env: { ...env, VITE_MOCK: "1" },
    },
  );
}

/** How the app listed the library before `Library::listed`. */
const OLD_LISTING = `    let rows = time("library_list (books, covers, reading, notes)", || {
        library
            .books()
            .unwrap()
            .into_iter()
            .map(|b| {
                let cover = library.cover_file(b.id);
                let reading = library.reading(b.id).unwrap();
                let annotations = library.annotation_count(b.id).unwrap();
                (b, cover, reading, annotations)
            })
            .collect::<Vec<_>>()
    });
`;

const git = (...args) =>
  execFileSync("git", args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1 << 26,
  });

/** What a build would be made from now. */
async function sourceState() {
  const changes = createHash("sha256").update(git("diff", "HEAD", "--binary"));
  const untracked = git("ls-files", "--others", "--exclude-standard", "-z")
    .split("\0")
    .filter(Boolean);
  for (const file of untracked)
    changes.update(file).update(await readFile(join(root, file)));
  const dirty = git("status", "--porcelain").trim() !== "";
  return {
    commit: git("rev-parse", "HEAD").trim(),
    base: git("rev-parse", values.base).trim(),
    changes: dirty ? changes.digest("hex").slice(0, 12) : null,
  };
}

const describe = (s) =>
  `${s.commit.slice(0, 7)}${s.changes ? ` with uncommitted changes (${s.changes})` : ""}`;

/** The state `prepare` built, if the tree is still in it. */
async function preparedState() {
  let built;
  try {
    built = JSON.parse(await readFile(join(bench, "prepared.json"), "utf8"));
  } catch {
    throw new Error(
      "Nothing is built: run `just bench-compare prepare` first.",
    );
  }
  const now = await sourceState();
  if (
    built.commit !== now.commit ||
    built.changes !== now.changes ||
    built.base !== now.base
  ) {
    throw new Error(
      `The builds are of ${describe(built)} against ${built.base.slice(0, 7)}, and the tree is now ${describe(now)} against ${now.base.slice(0, 7)}. Run \`just bench-compare prepare\` again.`,
    );
  }
  return built;
}

async function prepare() {
  const state = await sourceState();
  await rm(bench, { recursive: true, force: true });
  await mkdir(join(bench, "bin"), { recursive: true });
  await mkdir(base, { recursive: true });
  const archive = join(bench, "base.tar");
  run("git", ["archive", "--output", archive, values.base]);
  run("tar", ["-xf", archive, "-C", base]);
  await rm(archive);

  const example = "crates/core/examples/large_library.rs";
  const source = await readFile(join(root, example), "utf8");
  const from = source.indexOf('    let rows = time("library_list');
  const to = source.indexOf("    // The JSON values");
  if (from < 0 || to < from)
    throw new Error(`${example} no longer has the listing block`);
  await mkdir(join(base, "crates/core/examples"), { recursive: true });
  await writeFile(
    join(base, example),
    source.slice(0, from) + OLD_LISTING + source.slice(to),
  );
  for (const file of [
    "app/src/main.tsx",
    "app/src/dev/mockBackend.ts",
    "app/src/dev/syntheticLibrary.ts",
  ]) {
    await copyFile(join(root, file), join(base, file));
  }
  await symlink(
    join(root, "app/node_modules"),
    join(base, "app/node_modules"),
    "junction",
  );

  await buildRust("before", base);
  await buildRust("after", root);
  if ((await readFile(bin("before"))).equals(await readFile(bin("after"))))
    throw new Error(
      "Both builds came out the same: is the base the tree you have?",
    );
  buildUi("before", base);
  buildUi("after", root);
  if (JSON.stringify(await sourceState()) !== JSON.stringify(state))
    throw new Error("The tree changed while building. Run `prepare` again.");
  await writeFile(join(bench, "prepared.json"), JSON.stringify(state));
  console.log(
    "\nBuilt. Now run `just bench-compare run` with the machine idle.",
  );
}

const load = () =>
  loadavg()
    .map((n) => n.toFixed(1))
    .join(", ");

/** The example's printed figures: name → size → value. */
function parseRust(output, into) {
  let size;
  for (const line of output.split("\n")) {
    const header = /^(\d+) books/.exec(line);
    if (header) size = Number(header[1]);
    const figure = /^ {2}([^(].*?)\s+([\d.]+) (ms|MB)$/.exec(line);
    if (figure)
      add(into, `${figure[1]}, ${figure[3]}`, size, Number(figure[2]));
  }
}

function add(into, name, size, value) {
  if (!into.has(name)) into.set(name, new Map());
  if (!into.get(name).has(size)) into.get(name).set(size, []);
  into.get(name).get(size).push(value);
}

function show(samples) {
  if (!samples) return "-";
  if (typeof samples[0] !== "number") return samples[0];
  const sorted = [...samples].sort((a, b) => a - b);
  const n = (v) =>
    v.toLocaleString("en-US", { maximumFractionDigits: v < 10 ? 1 : 0 });
  return `${n(sorted[Math.floor(sorted.length / 2)])} (${n(sorted[0])}–${n(sorted.at(-1))})`;
}

function table(before, after) {
  const head = sizes.map(
    (s) =>
      `${s.toLocaleString("en-US")}: before | ${s.toLocaleString("en-US")}: after`,
  );
  const lines = [
    `| Measure | ${head.join(" | ")} |`,
    `| --- |${" ---: |".repeat(sizes.length * 2)}`,
  ];
  for (const [name, bySize] of after) {
    const cells = sizes.map(
      (s) => `${show(before.get(name)?.get(s))} | ${show(bySize.get(s))}`,
    );
    lines.push(`| ${name} | ${cells.join(" | ")} |`);
  }
  return lines.join("\n");
}

/** The sides in turn, the other one first each time, so that neither always
 * runs on a machine the other has just warmed or tired. */
const pair = (sample) =>
  sample % 2 ? ["before", "after"] : ["after", "before"];

async function measure() {
  const built = await preparedState();
  const samples = Number(values.samples);
  const results = {
    rust: { before: new Map(), after: new Map() },
    ui: { before: new Map(), after: new Map() },
  };
  const loads = [`start: ${load()}`];
  const json = join(bench, "ui-sample.json");
  const ui = (side, sizesToRun) => {
    run(
      process.execPath,
      [
        join(root, "scripts/bench-ui.mjs"),
        "--port",
        values.port,
        "--dist",
        join(bench, `dist-${side}`),
        "--json",
        json,
        ...sizesToRun.map(String),
      ],
      { stdio: ["ignore", "ignore", "inherit"], timeout: 3_600_000 },
    );
  };
  const rust = (side) => {
    const out = spawnSync(bin(side), [], {
      env,
      encoding: "utf8",
      maxBuffer: 1 << 26,
    });
    if (out.status !== 0)
      throw new Error(`${side} benchmark failed:\n${out.stderr}`);
    return out.stdout;
  };

  console.log("Warming up (not recorded)");
  for (const side of ["before", "after"]) {
    rust(side);
    ui(side, [1000]);
  }
  // Rust first, then the interface, alternating sides so drift affects both.
  for (const [kind, once] of [
    ["rust", (side) => parseRust(rust(side), results.rust[side])],
    [
      "ui",
      async (side) => {
        ui(side, sizes);
        for (const [name, bySize] of JSON.parse(await readFile(json, "utf8"))) {
          for (const [size, found] of Object.entries(bySize))
            for (const value of found)
              add(results.ui[side], name, Number(size), value);
        }
      },
    ],
  ]) {
    for (let i = 1; i <= samples; i++) {
      for (const side of pair(i)) await once(side);
      loads.push(`${kind} sample ${i} (${pair(i)[0]} first): ${load()}`);
      console.log(loads.at(-1));
    }
  }
  loads.push(`end: ${load()}`);

  const report = [
    `${new Date().toISOString()}, base ${built.base.slice(0, 7)}, after ${describe(built)}.`,
    `${cpus()[0].model}, ${cpus().length} cores, ${process.platform} ${release()}. ${samples} samples each; median (fastest–slowest).`,
    "",
    "### Library and commands (ms unless stated)",
    "",
    table(results.rust.before, results.rust.after),
    "",
    "### Interface (ms unless stated)",
    "",
    table(results.ui.before, results.ui.after),
    "",
    "### Load averages (1, 5 and 15 minutes)",
    "",
    ...loads.map((l) => `- ${l}`),
    "",
  ].join("\n");
  const file = join(bench, "results.md");
  await writeFile(file, report);
  await writeFile(
    join(bench, "results.json"),
    JSON.stringify(results, (_, v) =>
      v instanceof Map ? Object.fromEntries(v) : v,
    ),
  );
  console.log(`\n${report}\nWritten to ${file}`);
}

const command = positionals[0];
if (command === "prepare") await prepare();
else if (command === "run") await measure();
else {
  console.error(
    "usage: bench-compare.mjs prepare|run [--samples 5] [--base rev] [--port N]",
  );
  process.exit(1);
}
