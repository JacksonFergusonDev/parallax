// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import readerPage from "../../reader.html?raw";
import { violations } from "../a11y/axe";
import { keptByControl, setUpPanels } from "./panels";

const element = (id: string) => document.getElementById(id) as HTMLElement;

beforeEach(() => {
  // The reader window's own markup, without its script.
  const page = new DOMParser().parseFromString(readerPage, "text/html");
  page.querySelectorAll("script").forEach((script) => script.remove());
  document.body.innerHTML = page.body.innerHTML;
  document.title = page.title;
});

describe("the reader window", () => {
  it("has no axe violations with every control showing", async () => {
    document
      .querySelectorAll("[hidden]")
      .forEach((node) => node.removeAttribute("hidden"));
    element("title").textContent = "Dune"; // Set when a book opens.
    expect(await violations()).toEqual([]);
  });

  it("moves into a panel and back to its button", () => {
    const panels = setUpPanels(() => {});
    element("appearance").click();
    expect(element("settings").contains(document.activeElement)).toBe(true);
    expect(element("appearance").getAttribute("aria-expanded")).toBe("true");
    panels.close();
    expect(document.activeElement).toBe(element("appearance"));
  });

  it("leaves Space to a button and the scroll keys to a panel", () => {
    const button = element("appearance");
    const panel = element("toc");
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", bubbles: true }),
    );
    button.focus();
    expect(keptByControl("next", " ", button)).toBe(true);
    button.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(keptByControl("next", " ", button)).toBe(false);
    expect(keptByControl("next", "ArrowDown", panel)).toBe(true);
    expect(keptByControl("next", " ", document.body)).toBe(false);
    expect(keptByControl("close", "Escape", panel)).toBe(false);
  });
});
