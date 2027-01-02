// The frontend boundaries described in engineering/architecture.md. Files are
// parsed rather than searched, so comments and strings don't count, and a type
// import is told apart from one that loads the module.
// scripts/tests/test_architecture.py covers the Rust.
// @ts-expect-error Node types are not part of the browser application.
import { readFileSync } from "node:fs";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import { sourceFiles, sourceRoot } from "./design/testing";

interface Import {
  /** A path under app/src, or a package's name. */
  to: string;
  /** What's taken by name. `*` is the whole module. */
  names: string[];
  /** Erased when built, so it loads nothing. */
  typeOnly: boolean;
}

const isTest = (path: string) => /\.test\.tsx?$/.test(path);
/** Modules that only tests may use. */
const isTestHelper = (path: string) =>
  /(^|\/)testing\.tsx?$/.test(path) ||
  ["a11y/axe.ts", "a11y/mockApp.ts"].includes(path);

const production = sourceFiles.filter(
  (path) => /\.tsx?$/.test(path) && !isTest(path) && !isTestHelper(path),
);

/** What an import in `from` leads to. */
function resolve(from: string, to: string): string {
  if (!to.startsWith(".")) return to;
  const path = new URL(to, new URL(from, sourceRoot)).href.slice(
    sourceRoot.href.length,
  );
  const found = ["", ".ts", ".tsx", ".d.ts"]
    .map((extension) => path + extension)
    .find((file) => sourceFiles.includes(file) && /\.\w+$/.test(file));
  // Anything else with an extension, such as tauri.conf.json, isn't a module here.
  if (!found && !/\.\w+(\?\w+)?$/.test(to))
    throw new Error(`${from} imports ${to}, which this check can't find`);
  return found ?? to;
}

/** The names a `{ a, type B }` list takes, and whether all are types. */
const named = (
  list: ts.NodeArray<ts.ImportSpecifier | ts.ExportSpecifier>,
): Pick<Import, "names" | "typeOnly"> => ({
  names: list.map((item) => (item.propertyName ?? item.name).text),
  typeOnly: list.length > 0 && list.every((item) => item.isTypeOnly),
});

function importsIn(path: string, source: string): Import[] {
  const found: Import[] = [];
  const add = (
    to: ts.Node | undefined,
    { names, typeOnly }: Pick<Import, "names" | "typeOnly">,
  ) => {
    if (to && ts.isStringLiteralLike(to))
      found.push({ to: resolve(path, to.text), names, typeOnly });
  };
  const visit = (node: ts.Node) => {
    if (ts.isImportDeclaration(node)) {
      const clause = node.importClause;
      const bindings = clause?.namedBindings;
      const taken =
        bindings && ts.isNamedImports(bindings)
          ? named(bindings.elements)
          : { names: bindings ? ["*"] : [], typeOnly: false };
      add(node.moduleSpecifier, {
        names: clause?.name ? ["default", ...taken.names] : taken.names,
        typeOnly:
          clause?.phaseModifier === ts.SyntaxKind.TypeKeyword ||
          (taken.typeOnly && !clause?.name),
      });
    } else if (ts.isExportDeclaration(node)) {
      const clause = node.exportClause;
      const taken =
        clause && ts.isNamedExports(clause)
          ? named(clause.elements)
          : { names: ["*"], typeOnly: false };
      add(node.moduleSpecifier, {
        names: taken.names,
        typeOnly: node.isTypeOnly || taken.typeOnly,
      });
    } else if (
      ts.isCallExpression(node) &&
      node.expression.kind === ts.SyntaxKind.ImportKeyword
    ) {
      add(node.arguments[0], { names: ["*"], typeOnly: false });
    } else if (
      ts.isImportTypeNode(node) &&
      ts.isLiteralTypeNode(node.argument)
    ) {
      add(node.argument.literal, { names: ["*"], typeOnly: true });
    }
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile(path, source, ts.ScriptTarget.Latest));
  return found;
}

const graph = new Map(
  production.map((path) => [
    path,
    importsIn(path, readFileSync(new URL(path, sourceRoot), "utf8")),
  ]),
);

/** The files `path` loads when it runs. */
const loads = (path: string) =>
  (graph.get(path) ?? []).filter((used) => !used.typeOnly).map(({ to }) => to);

/** Every production import that `broken` picks, as "a.ts imports b.ts". */
const offenders = (broken: (from: string, used: Import) => boolean) =>
  production.flatMap((from) =>
    graph
      .get(from)!
      .filter((used) => broken(from, used))
      .map(({ to, names }) => `${from} imports ${names.join(", ")} from ${to}`),
  );

/** How `start` comes to load `target`, or undefined when it doesn't. */
function route(start: string, target: string): string[] | undefined {
  const from = new Map<string, string | undefined>([[start, undefined]]);
  // A Map visits what's added to it on the way.
  for (const [path] of from) {
    if (path === target) {
      const steps = [path];
      for (let at = from.get(path); at; at = from.get(at)) steps.unshift(at);
      return steps;
    }
    for (const next of loads(path)) if (!from.has(next)) from.set(next, path);
  }
}

describe("frontend boundaries", () => {
  it("reads every kind of import", () => {
    const source = `
      // import { a } from "./App";
      import "./main";
      import React, { type FC } from "react";
      import * as menu from "./menu";
      import type { Book } from "./api/library";
      import { type Kobo, type Kindle as K } from "./device";
      import { type Sort, collator as c } from "./sort";
      export { stats } from "./stats";
      export * from "./genres";
      type Lazy = import("./menu").Menu;
      const later = () => import("./App");
    `;
    expect(
      importsIn("x.ts", source).map(
        ({ to, names, typeOnly }) =>
          `${typeOnly ? "type " : ""}${names.join(",")} ${to}`,
      ),
    ).toEqual([
      " main.tsx",
      "default,FC react",
      "* menu.ts",
      "type Book api/library.ts",
      "type Kobo,Kindle device.ts",
      "Sort,collator sort.ts",
      "stats stats.ts",
      "* genres.ts",
      "type * menu.ts",
      "* App.tsx",
    ]);
  });

  it("calls and hears the app only through api/ipc.ts", () => {
    // These two ask the app nothing. The mocks in dev/ stand in for the app.
    const harmless = ["isTauri", "convertFileSrc"];
    expect(
      offenders(
        (from, { to, names, typeOnly }) =>
          !typeOnly &&
          from !== "api/ipc.ts" &&
          !from.startsWith("dev/") &&
          // The bare package holds both of the others.
          (["@tauri-apps/api", "@tauri-apps/api/event"].includes(to) ||
            (to === "@tauri-apps/api/core" &&
              !names.every((name) => harmless.includes(name)))),
      ),
      "Use call, on or progressArgs from api/ipc.ts, which are typed from the Rust.",
    ).toEqual([]);
  });

  it("takes only types from api/bindings.ts", () => {
    expect(
      offenders(
        (from, { to, typeOnly }) =>
          to === "api/bindings.ts" && !from.startsWith("api/") && !typeOnly,
      ),
      "api/bindings.ts is generated and holds only types: use `import type`.",
    ).toEqual([]);
  });

  it.each(["about/main.tsx", "reader/main.ts", "settings/main.tsx"])(
    "keeps the library window's cache out of %s",
    (entry) => {
      expect(graph.has(entry), `${entry} has moved: update this test`).toBe(
        true,
      );
      expect(
        route(entry, "api/cached.ts"),
        "Only the library window's changes keep the cache right. Use call from api/ipc.ts here, in a module that doesn't import api/cached.ts.",
      ).toBeUndefined();
    },
  );

  it("lets only App.tsx use the shell, and only main.tsx use App.tsx", () => {
    expect(
      offenders(
        (from, { to }) =>
          (to.startsWith("shell/") &&
            from !== "App.tsx" &&
            !from.startsWith("shell/")) ||
          (to === "App.tsx" && from !== "main.tsx"),
      ),
      "App.tsx and shell/ put the library window together from everything else. Pass what's needed as a prop, or move what's shared out of shell/.",
    ).toEqual([]);
  });

  it("keeps test helpers out of the app", () => {
    expect(
      offenders((_, { to }) => isTest(to) || isTestHelper(to)),
      "Only tests may import test helpers. Move what the app needs out of them.",
    ).toEqual([]);
  });

  it("keeps made-up ids out of the app", () => {
    expect(
      offenders(
        (from, { to }) => to === "dev/ids.ts" && !from.startsWith("dev/"),
      ),
      "Ids come from the app, which says what each one names. Pass the one you have.",
    ).toEqual([]);
  });

  it("has no import cycles", () => {
    const done = new Set<string>();
    const cycles: string[] = [];
    const visit = (path: string, above: string[]) => {
      if (above.includes(path)) {
        cycles.push(
          [...above.slice(above.indexOf(path)), path].join(" imports "),
        );
        return;
      }
      if (done.has(path)) return;
      for (const next of loads(path)) visit(next, [...above, path]);
      done.add(path);
    };
    production.forEach((path) => visit(path, []));
    expect(
      cycles,
      "Move what these files share into a module that imports none of them. Type imports don't count.",
    ).toEqual([]);
  });
});
