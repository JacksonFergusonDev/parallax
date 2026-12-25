// @vitest-environment jsdom
// Settings and About against the browser mock.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";
import { installMockBackend } from "../dev/mockBackend";
import { SettingsApp } from "../settings/SettingsApp";
import { violations } from "./axe";
import { activate, control, press, sleep, waitFor } from "./testing";

beforeAll(() => installMockBackend("settings"));

const tabs = () => [...document.querySelectorAll<HTMLElement>('[role="tab"]')];

describe("Settings", { timeout: 30_000 }, () => {
  it("has no axe violations in any pane, reached with the arrows", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    await act(async () => root.render(<SettingsApp />));
    await waitFor(() => tabs().length || null);
    await activate(tabs()[0]);
    for (let i = 0; i < tabs().length; i++) {
      await sleep(300);
      const current = tabs()[i];
      expect(current.getAttribute("aria-selected")).toBe("true");
      expect(await violations()).toEqual([]);
      await press("ArrowRight");
    }
    expect(document.activeElement).toBe(tabs()[0]);
    await act(async () => root.unmount());
    host.remove();
  });
});

describe("About", () => {
  it("has no axe violations", async () => {
    document.body.innerHTML = '<div id="root"></div>';
    await act(() => import("../about/main"));
    await control(/GitHub/);
    expect(await violations()).toEqual([]);
  });
});
