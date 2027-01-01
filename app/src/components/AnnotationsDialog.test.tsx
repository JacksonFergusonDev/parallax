// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { AnnotationsDialog } from "./AnnotationsDialog";
import type { Book } from "../api/library";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

it("shows highlights made in Parallax, even with none from a device", async () => {
  (
    globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
  ).IS_REACT_ACT_ENVIRONMENT = true;
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "book_highlights"
      ? [{ id: 1, text: "Made here.", note: "Mine" }]
      : [],
  );
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () => {
    root.render(
      <AnnotationsDialog
        book={{ id: 1, title: "Dune" } as Book}
        onClose={() => undefined}
      />,
    );
  });
  expect(host.textContent).toContain("1 highlight");
  expect(host.textContent).toContain("Highlighted in Parallax");
  expect(host.textContent).toContain("Made here.");
  expect(host.textContent).not.toContain("Nothing yet");
  const exports = [...host.querySelectorAll("button")].filter((b) =>
    b.textContent?.startsWith("Export"),
  );
  expect(exports.map((b) => b.disabled)).toEqual([false, false]);
  act(() => root.unmount());
  host.remove();
});
