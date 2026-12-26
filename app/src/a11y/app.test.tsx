// @vitest-environment jsdom
// The main window against the browser mock: every view and dialog passes axe,
// and every dialog can be left with the keyboard. To cover a new one, add a
// line to VIEWS or DIALOGS.
import { StrictMode, act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";
import App from "../App";
import { installMockBackend } from "../dev/mockBackend";
import { violations } from "./axe";
import {
  activate,
  control,
  nameOf,
  loadImages,
  openDialog,
  settled,
  press,
  sleep,
  waitFor,
} from "./testing";

const tab = (name: RegExp) => async () =>
  activate(await control(name, '[role="tab"]'));
const button = async (name: string | RegExp) => activate(await control(name));

async function library() {
  // A search from before would hide the books the others look for.
  await find("");
  await tab(/^Library$/)();
  await activate(await control(/^Covers/));
}

async function highlights() {
  await tab(/^Reading/)();
  await button(/^Highlights$/);
  await control(/^Export…$/);
}

/** Types in the library's search field. */
async function find(words: string) {
  const field = document.querySelector<HTMLInputElement>("input.search")!;
  await act(async () => {
    field.focus();
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(field, words);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

/** Each view, and how to get there from the library. */
const VIEWS: [string, () => Promise<void>][] = [
  ["the library grid", async () => {}],
  ["the library list", () => button(/^List$/)],
  ["the book details", () => button(/^Dune by/)],
  ["the Kobo", tab(/^On Kobo/)],
  [
    "the Kobo list",
    async () => {
      await tab(/^On Kobo/)();
      await button(/^List$/);
    },
  ],
  ["Reading, from the Kobo", tab(/^Reading/)],
  [
    "Reading, from Goodreads",
    async () => {
      await tab(/^Reading/)();
      await button(/^Goodreads$/);
      await sleep(400);
    },
  ],
  ["Reading, every highlight", highlights],
  [
    "Reading, highlights by book",
    async () => {
      await highlights();
      await button(/^By book$/);
    },
  ],
];

const libraryTool = (name: RegExp) => async () => {
  await button("Library tools");
  await button(name);
};
const koboTool = (name: RegExp) => async () => {
  await tab(/^On Kobo/)();
  await button("Kobo tools");
  await button(name);
};
const fromDetails = (name: RegExp) => async () => {
  await button(/^Dune by/);
  await button(name);
};

/** Selects each book in turn until `found` says this is the one. */
async function forEachBook(found: () => Promise<boolean>) {
  for (const card of document.querySelectorAll<HTMLElement>(
    ".tab-panel:not([hidden]) .card",
  )) {
    await activate(card);
    await sleep(100);
    if (await found()) return;
  }
  throw new Error("no book offers that");
}

/** Each dialog, how to open it from the library, and the control that should
 * have the keyboard again once it closes. */
const DIALOGS: [string, () => Promise<void>, RegExp][] = [
  ["Library tools", () => button("Library tools"), /^Library tools$/],
  ["Tune up library", () => button("Tune up library"), /^Tune up library$/],
  ["Find metadata", libraryTool(/^Find metadata/), /^Library tools$/],
  ["Find duplicates", libraryTool(/^Find duplicates/), /^Library tools$/],
  ["Tidy genres", libraryTool(/^Tidy genres/), /^Library tools$/],
  ["Check library", libraryTool(/^Check library/), /^Library tools$/],
  ["Export library", libraryTool(/^Export library/), /^Library tools$/],
  ["Revert changes", libraryTool(/^Revert changes/), /^Library tools$/],
  [
    "Import from calibre",
    libraryTool(/^Import from calibre/),
    /^Library tools$/,
  ],
  [
    "Import from Goodreads",
    libraryTool(/^Import from Goodreads/),
    /^Library tools$/,
  ],
  [
    "Choose a cover",
    async () => {
      await fromDetails(/^Change cover/)();
      await activate(await control(/^Find cover online/, '[role="menuitem"]'));
    },
    /^Change cover/,
  ],
  [
    "Upscale cover",
    async () => {
      // Offered only for a cover that could be better.
      await forEachBook(async () => {
        await button(/^Change cover/);
        const item = [...document.querySelectorAll('[role="menuitem"]')].find(
          (el) => /Upscale cover/.test(el.textContent ?? ""),
        );
        if (item) await activate(item as HTMLElement);
        else await press("Escape");
        return !!item;
      });
    },
    /^Change cover/,
  ],
  [
    "Highlights and notes",
    async () => {
      // The mock has one book with highlights.
      await forEachBook(async () =>
        /Highlights and notes/.test(
          document.querySelector(".panel-slot")?.textContent ?? "",
        ),
      );
      await button(/^Highlights and notes/);
    },
    /^Highlights and notes/,
  ],
  [
    "Search inside books",
    async () => {
      await find("the sea");
      await press("Enter");
      await waitFor(() => document.querySelector(".inside-passage"));
    },
    /^Search$/,
  ],
  [
    "Export highlights",
    async () => {
      await highlights();
      await button(/^Export…$/);
    },
    /^Export…$/,
  ],
  ["Review new books", () => button(/^Add books/), /^Add books/],
  [
    "Kobo tools",
    async () => {
      await tab(/^On Kobo/)();
      await button("Kobo tools");
    },
    /^Kobo tools$/,
  ],
  ["Automatic collections", koboTool(/^Automatic collections/), /^Kobo tools$/],
  [
    "Folders to collections",
    koboTool(/^Folders to collections/),
    /^Kobo tools$/,
  ],
  ["Check this Kobo", koboTool(/^Check this Kobo/), /^Kobo tools$/],
  ["About this Kobo", koboTool(/^About this Kobo/), /^Kobo tools$/],
  [
    "New collection",
    async () => {
      await tab(/^On Kobo/)();
      await button("New collection");
    },
    /^New collection$/,
  ],
];

beforeAll(async () => {
  loadImages();
  installMockBackend();
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () =>
    createRoot(host).render(
      <StrictMode>
        <App />
      </StrictMode>,
    ),
  );
  await control(/^Dune by/);
});

/** Closes every dialog. One that's still sending ignores Escape until it's
 * done, and left open it would be taken for the next test's. */
const close = async () => {
  for (let i = 0; document.querySelector('[role="dialog"]'); i++) {
    if (i === 800) throw new Error("a dialog won't close");
    await press("Escape");
    await sleep(25);
  }
};

// The mock answers slowly, and CI machines more slowly still.
describe("views", { timeout: 30_000 }, () => {
  it.each(VIEWS)("%s has no axe violations", async (_, go) => {
    await library();
    await go();
    await sleep(400);
    expect(await violations()).toEqual([]);
  });
});

describe("dialogs", { timeout: 30_000 }, () => {
  it.each(DIALOGS)(
    "%s is named, passes axe and closes with Escape",
    async (_, open, opener) => {
      await close();
      await library();
      await open();
      await openDialog();
      await sleep(100);
      const dialog = await settled();
      expect(dialog.getAttribute("aria-modal")).toBe("true");
      expect(dialog.getAttribute("aria-label")).toBeTruthy();
      expect(dialog.contains(document.activeElement)).toBe(true);
      expect(await violations()).toEqual([]);
      await press("Escape");
      await waitFor(() => !document.querySelector('[role="dialog"]'));
      await sleep(50);
      expect(nameOf(document.activeElement!)).toMatch(opener);
    },
  );
});

describe("dialogs, further in", { timeout: 60_000 }, () => {
  const check = async () => {
    await sleep(100);
    await settled();
    expect(await violations()).toEqual([]);
  };

  it("Review new books passes axe on every screen", async () => {
    await close();
    await library();
    await button(/^Add books/);
    const seen: string[] = [];
    for (let screens = 0; screens < 8; screens++) {
      await check();
      const dialog = document.querySelector('[role="dialog"]')!;
      seen.push(dialog.querySelector("h2")!.textContent!);
      const next = dialog.querySelector<HTMLButtonElement>(
        ".form-actions .primary:not(:disabled)",
      );
      if (!next || /^Done$/.test(next.textContent ?? "")) break;
      await activate(next);
    }
    expect(seen).toEqual(
      expect.arrayContaining([
        "Check the book details",
        "Choose your covers",
        "Send to your Kobo?",
      ]),
    );
  });

  it("Check library passes axe with each kind of fix open", async () => {
    await close();
    await library();
    await libraryTool(/^Check library/)();
    await check();
    const cards = () => [
      ...document.querySelectorAll<HTMLButtonElement>(
        '[role="dialog"] .tool-card:not(:disabled)',
      ),
    ];
    expect(cards().length).toBeGreaterThan(1);
    for (let i = 0; i < cards().length; i++) {
      await activate(cards()[i]);
      await check();
    }
  });
});
