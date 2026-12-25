// @vitest-environment jsdom
// The main window's shortcuts, around dialogs and the details panel.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";
import App from "../App";
import { installMockBackend } from "../dev/mockBackend";
import { isMac } from "../platform";
import { activate, control, nameOf, press, sleep, waitFor } from "./testing";

// ⌘ on macOS, Ctrl elsewhere.
const mod = isMac() ? { metaKey: true } : { ctrlKey: true };

const selected = () =>
  document.querySelectorAll(
    '.tab-panel:not([hidden]) .card[aria-pressed="true"]',
  ).length;

beforeAll(async () => {
  installMockBackend();
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<App />));
  await control(/^Dune by/);
});

describe("the main window", { timeout: 30_000 }, () => {
  it("moves to the details and back to the book", async () => {
    const book = await control(/^Dune by/);
    await activate(book);
    await waitFor(() => document.querySelector(".panel-slot input"));
    await press("i", mod);
    expect(document.activeElement?.closest(".panel-slot")).not.toBeNull();
    await press("Escape");
    expect(selected()).toBe(0);
    expect(document.activeElement).toBe(book);
  });

  it("leaves the library alone behind a dialog", async () => {
    await activate(await control("Library tools"));
    await sleep(10);
    await press("a", mod);
    expect(selected()).toBe(0);
    await press("Escape");
    await sleep(10);
    expect(nameOf(document.activeElement!)).toBe("Library tools");
    await press("a", mod);
    expect(selected()).toBeGreaterThan(1);
  });
});
