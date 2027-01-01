// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { UpscaleReview } from "./UpscaleReview";
import type { Book } from "../api/library";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  convertFileSrc: (path: string) => `asset:${path}`,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const book = (id: number, title: string) => ({ id, title }) as Book;
const preview = (id: number) => ({
  id,
  run: id * 10,
  before: `/p/${id}-before.png`,
  after: `/p/${id}-after.png`,
  before_size: [300, 450],
  after_size: [1120, 1680],
});

describe("UpscaleReview", () => {
  let root: Root;
  let host: HTMLDivElement;
  const onChanged = vi.fn();
  const onClose = vi.fn();
  const calls = (command: string) =>
    vi.mocked(invoke).mock.calls.filter(([c]) => c === command);

  const show = async (books: Book[]) => {
    await act(async () => {
      root.render(
        <UpscaleReview books={books} onChanged={onChanged} onClose={onClose} />,
      );
    });
  };
  const button = (label: string) =>
    [...host.querySelectorAll("button")].find((b) => b.textContent === label);
  const click = (label: string) =>
    act(async () => {
      button(label)?.click();
    });

  beforeEach(() => {
    (
      globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true;
    vi.mocked(invoke).mockReset();
    onChanged.mockReset();
    onClose.mockReset();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  it("changes a book only when its upscaled cover is kept", async () => {
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      const id = (args as { id: number } | undefined)?.id;
      if (command === "cover_upscale_preview") return preview(id!);
      if (command === "cover_upscale_apply") return book(id!, "Updated");
      return null;
    });
    await show([book(1, "Dune"), book(2, "Emma")]);

    expect(host.textContent).toContain("Dune · 1 of 2");
    await click("Keep original");
    expect(calls("cover_upscale_apply")).toEqual([]);
    expect(host.textContent).toContain("Emma · 2 of 2");

    await click("Use upscaled");
    expect(calls("cover_upscale_apply")).toEqual([
      ["cover_upscale_apply", { id: 2, run: 20 }],
    ]);
    expect(onChanged).toHaveBeenCalledOnce();
    expect(host.textContent).toContain("1 cover upscaled.");
  });

  it("skips covers that are already full size", async () => {
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      const id = (args as { id: number } | undefined)?.id;
      if (command === "cover_upscale_preview")
        return id === 1 ? null : preview(id!);
      return null;
    });
    await show([book(1, "Dune"), book(2, "Emma")]);

    expect(host.textContent).toContain("Emma · 1 of 1");
    await click("Keep original");
    expect(host.textContent).toContain("0 covers upscaled.");
    expect(host.textContent).not.toContain("full size");
  });

  it("closes itself once a single cover is decided", async () => {
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      const id = (args as { id: number } | undefined)?.id;
      if (command === "cover_upscale_preview") return preview(id!);
      return null;
    });
    await show([book(1, "Dune")]);
    expect(onClose).not.toHaveBeenCalled();
    await click("Keep original");
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("closes without a word if a single cover needs nothing", async () => {
    vi.mocked(invoke).mockResolvedValue(null);
    await show([book(1, "Dune")]);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("stops the job and stops asking when closed", async () => {
    let finish: (value: unknown) => void = () => {};
    vi.mocked(invoke).mockImplementation((command) =>
      command === "cover_upscale_preview"
        ? new Promise((resolve) => (finish = resolve))
        : Promise.resolve(null),
    );
    await show([book(1, "Dune"), book(2, "Emma")]);

    act(() => root.unmount());
    expect(calls("cover_upscale_cancel")).toHaveLength(1);

    await act(async () => finish(preview(1)));
    expect(calls("cover_upscale_preview")).toHaveLength(1);
    root = createRoot(host);
  });

  it("shows why upscaling failed", async () => {
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "cover_upscale_preview") throw "the model failed";
      return null;
    });
    await show([book(1, "Dune")]);
    expect(host.textContent).toContain("the model failed");
    expect(button("Cancel")).toBeDefined();
  });

  describe("the detailed model", () => {
    let finish: (value: unknown) => void;
    let fail: (reason: unknown) => void;
    let finishApply: ((value: unknown) => void) | null = null;
    beforeEach(() => {
      finishApply = null;
      vi.mocked(invoke).mockImplementation((command, args) => {
        const { id, detailed } = (args ?? {}) as {
          id?: number;
          detailed?: boolean;
        };
        if (command === "cover_upscale_preview")
          return detailed
            ? new Promise((resolve, reject) => {
                finish = resolve;
                fail = reject;
              })
            : Promise.resolve(preview(id!));
        if (command === "cover_upscale_apply")
          return finishApply
            ? new Promise((resolve) => (finishApply = resolve))
            : Promise.resolve(book(id!, "Updated"));
        return Promise.resolve(null);
      });
    });
    const detailedResult = () =>
      act(async () =>
        finish({
          ...preview(1),
          run: 99,
          before: "/p/1-99-before.png",
          after: "/p/1-99-after.png",
        }),
      );

    it("keeps whichever result is on screen", async () => {
      await show([book(1, "Dune"), book(2, "Emma")]);
      const beforeSrc = () =>
        host.querySelector<HTMLImageElement>('img[alt="Before"]')?.src;
      const afterSrc = () =>
        host.querySelector<HTMLImageElement>('img[alt="After"]')?.src;
      const fastBefore = beforeSrc();

      await click("Try detailed model");
      await detailedResult();
      expect(host.textContent).toContain("4xBHI_dat2_real");
      expect(beforeSrc()).toBe(fastBefore);
      expect(afterSrc()).toBe("asset:/p/1-99-after.png");

      await click("Fast");
      expect(host.textContent).toContain("realesr-general-x4v3");
      expect(beforeSrc()).toBe(fastBefore);
      expect(afterSrc()).toBe("asset:/p/1-after.png");
      await click("Detailed");
      await click("Use upscaled");
      expect(calls("cover_upscale_apply")).toEqual([
        ["cover_upscale_apply", { id: 1, run: 99 }],
      ]);
      // The next cover starts on the fast result again.
      expect(button("Try detailed model")).toBeDefined();
    });

    it("stops on request and ignores a late result", async () => {
      await show([book(1, "Dune")]);
      await click("Try detailed model");
      await click("Stop");
      expect(calls("cover_upscale_cancel_detailed")).toHaveLength(1);
      await detailedResult();
      expect(button("Detailed")).toBeUndefined();
      expect(button("Try detailed model")).toBeDefined();
    });

    it("is stopped by moving to the next cover", async () => {
      await show([book(1, "Dune"), book(2, "Emma")]);
      await click("Try detailed model");
      await click("Keep original");
      expect(calls("cover_upscale_cancel_detailed")).toHaveLength(1);
      await detailedResult();
      expect(host.textContent).toContain("Emma · 2 of 2");
      expect(button("Detailed")).toBeUndefined();
    });

    it("cancels an in-flight retry and disables model controls while saving", async () => {
      finishApply = () => {};
      await show([book(1, "Dune"), book(2, "Emma")]);
      await click("Try detailed model");
      await click("Use upscaled");
      expect(calls("cover_upscale_cancel_detailed")).toHaveLength(1);
      expect(button("Try detailed model")?.disabled).toBe(true);
      await detailedResult();
      expect(button("Detailed")).toBeUndefined();
      await act(async () => finishApply?.(book(1, "Updated")));
      expect(host.textContent).toContain("Emma · 2 of 2");
    });

    it("shows a detailed model error and clears it on next cover", async () => {
      await show([book(1, "Dune"), book(2, "Emma")]);
      await click("Try detailed model");
      await act(async () => fail("detailed model failed"));
      expect(host.textContent).toContain("detailed model failed");
      expect(button("Try detailed model")).toBeDefined();

      await click("Keep original");
      expect(host.textContent).not.toContain("detailed model failed");
      expect(host.textContent).toContain("Emma · 2 of 2");
    });
  });
});
