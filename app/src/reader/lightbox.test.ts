// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import readerPage from "../../reader.html?raw";
import { violations } from "../a11y/axe";
import {
  clampPan,
  clampZoom,
  extractImageInfo,
  isSafeImageUrl,
  scaleForNaturalZoom,
  setUpLightbox,
} from "./lightbox";

const element = (id: string) => document.getElementById(id) as HTMLElement;

beforeEach(() => {
  const page = new DOMParser().parseFromString(readerPage, "text/html");
  page.querySelectorAll("script").forEach((s) => s.remove());
  document.body.innerHTML = page.body.innerHTML;
  document.title = page.title;
  element("title").textContent = "Dune";
});

describe("lightbox pure helpers", () => {
  it("allows only blob: and data:image/ URLs", () => {
    expect(isSafeImageUrl("blob:tauri://localhost/abc")).toBe(true);
    expect(isSafeImageUrl("data:image/png;base64,AAAA")).toBe(true);
    expect(isSafeImageUrl("data:image/svg+xml;utf8,<svg/>")).toBe(true);
    expect(isSafeImageUrl("https://example.com/map.png")).toBe(false);
    expect(isSafeImageUrl("http://127.0.0.1:8931/beacon")).toBe(false);
    expect(isSafeImageUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeImageUrl("data:text/html,<script/>")).toBe(false);
  });

  it("clamps zoom and pan offsets within image bounds", () => {
    expect(clampZoom(0.1)).toBe(0.5);
    expect(clampZoom(10)).toBe(4);
    expect(clampZoom(2)).toBe(2);
    expect(
      clampPan(
        { x: 500, y: -500 },
        { width: 400, height: 300 },
        { width: 600, height: 500 },
        2,
      ),
    ).toEqual({ x: 100, y: -50 });
    expect(
      clampPan(
        { x: 50, y: 50 },
        { width: 200, height: 200 },
        { width: 600, height: 500 },
        1,
      ),
    ).toEqual({ x: 0, y: 0 });
  });

  it("computes natural scale factors", () => {
    expect(
      scaleForNaturalZoom(
        { width: 1000, height: 800 },
        { width: 500, height: 400 },
        1,
      ),
    ).toBe(2);
    expect(
      scaleForNaturalZoom(
        { width: 1000, height: 800 },
        { width: 500, height: 400 },
        2,
      ),
    ).toBe(4);
  });

  it("extracts figures and skips links, remote URLs, and tiny icons", () => {
    const doc = new DOMParser().parseFromString(
      `<body>
        <figure>
          <img id="good" src="data:image/png;base64,AA" alt="World map" width="400" height="300"/>
          <figcaption>Map of Arrakis</figcaption>
        </figure>
        <a href="ch2.xhtml"><img id="linked" src="data:image/png;base64,AA" width="400" height="300"/></a>
        <img id="remote" src="https://evil.test/x.png" width="400" height="300"/>
        <img id="tiny" src="data:image/png;base64,AA" width="16" height="16"/>
        <svg id="svgwrap" xmlns="http://www.w3.org/2000/svg"><title>Star chart</title><image href="blob:tauri://localhost/chart" width="600" height="400"/></svg>
      </body>`,
      "text/html",
    );
    const good = extractImageInfo(doc.getElementById("good"));
    expect(good).toMatchObject({
      src: "data:image/png;base64,AA",
      alt: "World map",
      caption: "Map of Arrakis",
    });
    expect(extractImageInfo(doc.getElementById("linked"))).toBeNull();
    expect(extractImageInfo(doc.getElementById("remote"))).toBeNull();
    expect(extractImageInfo(doc.getElementById("tiny"))).toBeNull();
    expect(
      extractImageInfo(doc.getElementById("tiny"), { allowSmall: true }),
    ).not.toBeNull();
    expect(extractImageInfo(doc.getElementById("svgwrap"))).toMatchObject({
      src: "blob:tauri://localhost/chart",
      caption: "Star chart",
    });
  });
});

describe("setUpLightbox", () => {
  it("opens, zooms, traps focus, closes on Escape, restores focus, and passes axe", async () => {
    const announce = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);
    opener.focus();

    const lb = setUpLightbox({ announce });
    lb.open(
      {
        src: "data:image/png;base64,AA",
        alt: "Harbor map",
        caption: "Harbor approach at dusk",
        naturalWidth: 800,
        naturalHeight: 600,
      },
      opener,
    );

    expect(lb.isOpen()).toBe(true);
    expect(element("lightbox-caption").textContent).toBe(
      "Harbor approach at dusk",
    );
    expect(document.activeElement).toBe(element("lightbox-close"));
    expect(await violations(element("lightbox"))).toEqual([]);

    // Zoom controls update state and aria-pressed.
    element("lightbox-200").click();
    expect(element("lightbox-200").getAttribute("aria-pressed")).toBe("true");
    expect(element("lightbox-zoom-label").textContent).toBe("200%");

    element("lightbox-fit").click();
    expect(element("lightbox-fit").getAttribute("aria-pressed")).toBe("true");
    expect(element("lightbox-zoom-label").textContent).toBe("Fit");

    // Keyboard '+' zooms in.
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "+", bubbles: true }),
    );
    expect(element("lightbox-fit").getAttribute("aria-pressed")).toBe("false");

    // Tab wraps focus inside the dialog.
    element("lightbox-close").focus();
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", bubbles: true }),
    );
    expect(element("lightbox").contains(document.activeElement)).toBe(true);

    // Escape closes and restores focus to opener.
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    expect(lb.isOpen()).toBe(false);
    expect(document.activeElement).toBe(opener);
  });

  it("watches a book document for clicks and keyboard activation without hijacking links", () => {
    const bookDoc = document.implementation.createHTMLDocument("Chapter");
    bookDoc.body.innerHTML = `
      <img id="pic" src="data:image/png;base64,AA" alt="Diagram" width="300" height="200"/>
      <a href="next.xhtml"><img id="linkpic" src="data:image/png;base64,AA" width="300" height="200"/></a>
    `;

    const lb = setUpLightbox();
    lb.watch(bookDoc);

    const pic = bookDoc.getElementById("pic")!;
    const linkPic = bookDoc.getElementById("linkpic")!;
    expect(pic.getAttribute("tabindex")).toBe("0");
    expect(pic.getAttribute("role")).toBe("button");
    expect(linkPic.hasAttribute("tabindex")).toBe(false);

    linkPic.click();
    expect(lb.isOpen()).toBe(false);

    pic.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(lb.isOpen()).toBe(true);
    lb.close();

    pic.click();
    expect(lb.isOpen()).toBe(true);
  });
});
