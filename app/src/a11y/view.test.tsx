// @vitest-environment jsdom
// What the main window says about the view in front.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";
import App from "../App";
import { installMockBackend } from "../dev/mockBackend";
import { activate, control, sleep, waitFor } from "./testing";

beforeAll(async () => {
  installMockBackend();
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<App />));
  await control(/^Dune by/);
});

const announced = () =>
  [...document.querySelectorAll("[data-announcer]")]
    .map((node) => node.textContent)
    .join(" ");

describe("searching", { timeout: 30_000 }, () => {
  it("announces the count for the view in front only", async () => {
    await activate(await control(/^On Kobo/, '[role="tab"]'));
    const search = await waitFor(() =>
      document.querySelector<HTMLInputElement>("input.search"),
    );
    await waitFor(
      () =>
        document.querySelectorAll(".tab-panel:not([hidden]) .card").length >
          1 || null,
    );
    await act(async () => {
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )!.set!.call(search, "dune");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await sleep(1000);
    const cards = document.querySelectorAll(
      ".tab-panel:not([hidden]) .card",
    ).length;
    expect(announced()).toMatch(
      new RegExp(`^\\s*${cards} of \\d+ books shown`),
    );
    const all = Number(announced().match(/of (\d+)/)![1]);
    expect(all).toBeLessThan(15); // the library's count is 15
  });
});

describe("markup the styles depend on", { timeout: 30_000 }, () => {
  it("keeps each menu button's arrow in one piece with its label", async () => {
    await activate(await control(/^Library/, '[role="tab"]'));
    await activate(await control(/^Dune by/));
    const trigger = await control(/^Change cover/);
    expect(trigger.childNodes).toHaveLength(1);
  });

  it("gives Tune up's progress line its one-line style", async () => {
    await activate(await control("Tune up library"));
    await activate(await control(/^Tune up$/));
    const line = await waitFor(() =>
      document.querySelector(".tune-up .tune-up-progress"),
    );
    expect(line.textContent).toMatch(/…|Looking up/);
  });
});
