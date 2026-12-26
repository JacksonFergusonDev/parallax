// @vitest-environment jsdom
// Escape doesn't throw away work in progress or choices made in a dialog.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";
import App from "../App";
import { installMockBackend } from "../dev/mockBackend";
import {
  activate,
  control,
  loadImages,
  openDialog,
  press,
  sleep,
  waitFor,
} from "./testing";

beforeAll(async () => {
  loadImages();
  installMockBackend();
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<App />));
  await control(/^Dune by/);
});

const button = async (name: RegExp) => activate(await control(name));
const box = () =>
  waitFor(() =>
    document.querySelector<HTMLInputElement>(
      '[role="dialog"] input[type="checkbox"]:not(:disabled)',
    ),
  );
const dialogs = () => document.querySelectorAll('[role="dialog"]').length;

/** Tries Escape, then leaves by the dialog's own buttons. */
async function held(...leave: RegExp[]) {
  await press("Escape");
  await sleep(20);
  expect(dialogs()).toBe(1);
  for (const name of leave.length ? leave : [/^(Cancel|Close|×)$/])
    await button(name);
  await waitFor(() => !dialogs());
}

async function tool(name: RegExp) {
  await activate(await control(/^Library/, '[role="tab"]'));
  await button(/^Library tools$/);
  await button(name);
  await openDialog();
}
async function koboTool(name: RegExp) {
  await activate(await control(/^On Kobo/, '[role="tab"]'));
  await button(/^Kobo tools$/);
  await button(name);
  await openDialog();
}

describe("Escape", { timeout: 30_000 }, () => {
  it("waits while highlights are being exported", async () => {
    await activate(await control(/^Reading/, '[role="tab"]'));
    await button(/^Highlights$/);
    await button(/^Export…$/);
    const dialog = await openDialog();
    // The mock's save panel never answers here, as one left open.
    await activate(await control(/^Choose folder…$/, "button", dialog));
    if (dialog.querySelector("[data-hold-escape]")) await held(/^Cancel$/);
    else throw new Error("the export finished before Escape was tried");
  });

  it("waits while metadata is being looked up", async () => {
    await tool(/^Find metadata/);
    await held();
  });

  it("keeps ticks changed in Find metadata", async () => {
    await tool(/^Find metadata/);
    await activate(await box());
    await held();
  });

  it("keeps ticks changed in Tidy genres", async () => {
    await tool(/^Tidy genres/);
    await activate(await box());
    await held();
  });

  it("keeps ticks changed in Find duplicates", async () => {
    await tool(/^Find duplicates/);
    await activate(await box());
    await held(/^Skip$/, /^Done$/);
  });

  it("keeps ticks changed in Folders to collections", async () => {
    await koboTool(/^Folders to collections/);
    await activate(await box());
    await held();
  });
});
