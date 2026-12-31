// @vitest-environment jsdom
// The keyboard patterns every view relies on, on the shared helpers.
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Dialog } from "../components/Dialog";
import { DropMenu } from "../components/DropMenu";
import { announce } from "./announce";
import { modalOpen } from "./layers";
import { radioGroup, tabList } from "./roving";
import { activate, control, press, sleep } from "./testing";

let root: Root | undefined;

async function render(node: React.ReactNode) {
  const host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  await act(async () => root!.render(node));
}

afterEach(async () => {
  await act(async () => root?.unmount());
  document.body.replaceChildren();
});

const focused = () => document.activeElement?.textContent;

function Nested() {
  const [outer, setOuter] = useState(false);
  const [inner, setInner] = useState(false);
  return (
    <>
      <button onClick={() => setOuter(true)}>Open</button>
      {outer && (
        <Dialog label="Outer" onClose={() => setOuter(false)}>
          <button>First</button>
          <button onClick={() => setInner(true)}>Second</button>
        </Dialog>
      )}
      {inner && (
        <Dialog label="Inner" onClose={() => setInner(false)}>
          <button>Only</button>
        </Dialog>
      )}
    </>
  );
}

describe("Dialog", () => {
  it("takes the keyboard, wraps Tab and closes one layer per Escape", async () => {
    await render(<Nested />);
    await activate(await control("Open"));
    const dialog = document.querySelector('[role="dialog"]');
    expect(document.activeElement).toBe(dialog);

    await press("Tab", { shiftKey: true });
    expect(focused()).toBe("Second");
    await press("Tab");
    expect(focused()).toBe("First");

    await activate(await control("Second"));
    expect(focused()).toBe("Only");
    await press("Escape");
    await sleep(10);
    expect(document.querySelector('[aria-label="Inner"]')).toBeNull();
    expect(focused()).toBe("Second");
    await press("Escape");
    await sleep(10);
    expect(focused()).toBe("Open");
  });

  it("pulls back a keyboard that leaves it", async () => {
    await render(<Nested />);
    await activate(await control("Open"));
    await act(async () => (await control("Open")).focus());
    await sleep(10);
    expect(focused()).toBe("First");
  });

  it("returns to a clicked button the browser never focused", async () => {
    await render(
      <>
        <input aria-label="Search" />
        <Nested />
      </>,
    );
    const field = document.querySelector("input")!;
    await act(async () => field.focus());
    // WebKit: a click leaves the focus where it was.
    const opener = await control("Open");
    await act(async () => opener.click());
    await press("Escape");
    await sleep(10);
    expect(document.activeElement).toBe(opener);
  });

  it("falls back when what opened it can't take the keyboard", async () => {
    const Gone = () => {
      const [open, setOpen] = useState(false);
      const [used, setUsed] = useState(false);
      return (
        <>
          <button role="tab" aria-selected="false">
            Elsewhere
          </button>
          <button role="tab" aria-selected="true">
            Library
          </button>
          <button
            disabled={used}
            onClick={() => {
              setOpen(true);
              setUsed(true);
            }}
          >
            Once
          </button>
          {open && (
            <Dialog label="Outer" onClose={() => setOpen(false)}>
              <button>Ok</button>
            </Dialog>
          )}
        </>
      );
    };
    await render(<Gone />);
    await activate(await control("Once"));
    await press("Escape");
    await sleep(10);
    expect(focused()).toBe("Library");
  });

  it("stays open on Escape while its work can't be stopped", async () => {
    await render(
      <Dialog label="Busy" onClose={null}>
        <button>Working</button>
      </Dialog>,
    );
    await press("Escape");
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();
  });
});

describe("a dialog left open in a hidden tab", () => {
  it("leaves the keyboard and announcements to what's showing", async () => {
    const shown = vi.fn();
    const hidden = vi.fn();
    const Tabs = ({ away }: { away: boolean }) => (
      <>
        <button>Behind</button>
        <div hidden={away}>
          <Dialog label="Left behind" onClose={hidden}>
            <button>Inside</button>
          </Dialog>
        </div>
      </>
    );
    await render(<Tabs away={false} />);
    expect(modalOpen()).toBe(true);
    await act(async () => root!.render(<Tabs away />));
    expect(modalOpen()).toBe(false);

    await press("Escape");
    expect(hidden).not.toHaveBeenCalled();

    // Nor does it stand in front of an earlier dialog that is showing.
    const host = document.body.appendChild(document.createElement("div"));
    const other = createRoot(host);
    await act(async () =>
      other.render(
        <Dialog label="Showing" onClose={shown}>
          <button>Ok</button>
        </Dialog>,
      ),
    );
    await act(async () => root!.render(<Tabs away={false} />));
    await act(async () => root!.render(<Tabs away />));
    await press("Escape");
    expect(shown).toHaveBeenCalledTimes(1);
    await act(async () => other.unmount());

    announce("Done.");
    await sleep(150);
    const region = [...document.querySelectorAll("[data-announcer]")].find(
      (node) => node.textContent === "Done.",
    );
    expect(region?.closest("[hidden]")).toBeNull();
  });
});

describe("DropMenu", () => {
  it("moves with the arrows and gives the keyboard back", async () => {
    const chosen = vi.fn();
    await render(
      <DropMenu trigger="Actions">
        {(pick) =>
          ["One", "Two", "Three"].map((name) => (
            <button
              key={name}
              role="menuitem"
              tabIndex={-1}
              onClick={pick(() => chosen(name))}
            >
              {name}
            </button>
          ))
        }
      </DropMenu>,
    );
    const trigger = await control(/Actions/);
    await activate(trigger);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(focused()).toBe("One");
    await press("ArrowUp");
    expect(focused()).toBe("Three");
    await press("ArrowDown");
    await press("End");
    await press("Home");
    expect(focused()).toBe("One");
    await press("Escape");
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(trigger);

    await activate(trigger);
    await press("ArrowDown");
    await activate(document.activeElement as HTMLElement);
    expect(chosen).toHaveBeenCalledWith("Two");
    expect(document.activeElement).toBe(trigger);
  });
});

function Choices({ kind }: { kind: "radio" | "tab" }) {
  const [value, setValue] = useState("B");
  return (
    <div
      role={kind === "tab" ? "tablist" : "radiogroup"}
      aria-label="Choices"
      ref={kind === "tab" ? tabList : radioGroup}
    >
      {["A", "B", "C"].map((name) => (
        <button
          key={name}
          role={kind}
          aria-checked={kind === "radio" ? value === name : undefined}
          aria-selected={kind === "tab" ? value === name : undefined}
          onClick={() => setValue(name)}
        >
          {name}
        </button>
      ))}
    </div>
  );
}

const tabStops = () =>
  [...document.querySelectorAll("button")]
    .filter((button) => button.tabIndex === 0)
    .map((button) => button.textContent);

describe.each(["radio", "tab"] as const)("a %s group", (kind) => {
  it("is one tab stop whose arrows move and choose", async () => {
    await render(<Choices kind={kind} />);
    expect(tabStops()).toEqual(["B"]);
    await act(async () => (await control("B")).focus());
    await press("ArrowRight");
    expect(focused()).toBe("C");
    expect(tabStops()).toEqual(["C"]);
    await press("ArrowRight");
    expect(focused()).toBe("A");
    await press("End");
    expect(focused()).toBe("C");
    await press("Home");
    expect(focused()).toBe("A");
    expect(tabStops()).toEqual(["A"]);
  });
});
