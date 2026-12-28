// Full-window zoomable lightbox for illustrations, maps and diagrams inside
// EPUB pages. Renders in the reader chrome outside the sandboxed publisher
// frame, accepting only local blob: and data:image/ sources.

export const MIN_ZOOM = 0.5;
export const MAX_ZOOM = 4;
export const ZOOM_STEP = 1.25;
export const PAN_STEP = 64;
const MIN_ILLUSTRATION_PX = 48;
const DRAG_THRESHOLD_PX = 5;
const OPEN_CLICK_GUARD_MS = 300;

export type ZoomMode = "fit" | "100" | "200" | "custom";

export interface LightboxImage {
  src: string;
  alt: string;
  caption: string;
  naturalWidth: number;
  naturalHeight: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

/** Only local archive blob URLs and inline image data URLs are allowed. */
export function isSafeImageUrl(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return lower.startsWith("blob:") || lower.startsWith("data:image/");
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(Math.max(zoom, MIN_ZOOM), MAX_ZOOM);
}

/** Clamps pan offset so the zoomed image can always be dragged to its edges
 * without disappearing off screen. */
export function clampPan(
  pan: Point,
  baseSize: Size,
  viewport: Size,
  scale: number,
): Point {
  const scaledW = baseSize.width * scale;
  const scaledH = baseSize.height * scale;
  const maxX = Math.max(0, (scaledW - viewport.width) / 2);
  const maxY = Math.max(0, (scaledH - viewport.height) / 2);
  return {
    x: Math.min(Math.max(pan.x, -maxX), maxX),
    y: Math.min(Math.max(pan.y, -maxY), maxY),
  };
}

/** Computes the CSS scale factor needed to show an image at `targetFactor`
 * (1.0 = 100%, 2.0 = 200%) relative to its fitted size in the viewport. */
export function scaleForNaturalZoom(
  natural: Size,
  fitted: Size,
  targetFactor: number,
): number {
  if (natural.width <= 0 || fitted.width <= 0) return clampZoom(targetFactor);
  return clampZoom((natural.width * targetFactor) / fitted.width);
}

function captionFor(el: Element): string {
  const figure = el.closest("figure");
  const figcaption = figure?.querySelector("figcaption")?.textContent?.trim();
  if (figcaption) return figcaption;
  const alt = el.getAttribute("alt")?.trim();
  if (alt) return alt;
  const title = el.getAttribute("title")?.trim();
  if (title) return title;
  if (el.tagName.toLowerCase() === "svg") {
    const svgTitle = el.querySelector("title, desc")?.textContent?.trim();
    if (svgTitle) return svgTitle;
  }
  return "";
}

/** Extracts safe image details from an `<img>` or `<svg><image>` inside a book
 * page. Returns `null` for linked images (`<a href>`), unsafe URLs, or tiny
 * inline ornaments. */
export function extractImageInfo(
  target: Element | null,
  { allowSmall = false }: { allowSmall?: boolean } = {},
): LightboxImage | null {
  if (!target) return null;
  // Never hijack navigation links wrapped around an image.
  if (target.closest("a[href]")) return null;

  const img =
    target.tagName.toLowerCase() === "img"
      ? (target as HTMLImageElement)
      : null;
  if (img) {
    const src = img.currentSrc || img.getAttribute("src") || "";
    if (!isSafeImageUrl(src)) return null;
    const width = img.naturalWidth || img.width || 0;
    const height = img.naturalHeight || img.height || 0;
    if (
      !allowSmall &&
      width > 0 &&
      height > 0 &&
      width < MIN_ILLUSTRATION_PX &&
      height < MIN_ILLUSTRATION_PX
    ) {
      return null;
    }
    const alt = img.getAttribute("alt")?.trim() ?? "";
    return {
      src,
      alt,
      caption: captionFor(img),
      naturalWidth: width,
      naturalHeight: height,
    };
  }

  const svg = target.closest("svg");
  if (svg && !svg.closest("a[href]")) {
    const svgImage = svg.querySelector("image");
    if (!svgImage) return null;
    const src =
      svgImage.getAttribute("href") ||
      svgImage.getAttributeNS("http://www.w3.org/1999/xlink", "href") ||
      svgImage.getAttribute("xlink:href") ||
      "";
    if (!isSafeImageUrl(src)) return null;
    const width = Number(svgImage.getAttribute("width")) || 0;
    const height = Number(svgImage.getAttribute("height")) || 0;
    if (
      !allowSmall &&
      width > 0 &&
      height > 0 &&
      width < MIN_ILLUSTRATION_PX &&
      height < MIN_ILLUSTRATION_PX
    ) {
      return null;
    }
    const caption = captionFor(svg);
    return {
      src,
      alt: caption,
      caption,
      naturalWidth: width,
      naturalHeight: height,
    };
  }

  return null;
}

const element = <T extends HTMLElement>(id: string) =>
  document.getElementById(id) as T;

export interface LightboxOptions {
  announce?: (message: string) => void;
  onFallbackFocus?: () => void;
}

const PREPARED_ATTR = "data-parallax-lightbox";

export function setUpLightbox(options: LightboxOptions = {}) {
  const announce = options.announce ?? (() => {});
  const onFallbackFocus = options.onFallbackFocus ?? (() => {});

  const overlay = element("lightbox");
  const stage = element("lightbox-stage");
  const imgEl = element<HTMLImageElement>("lightbox-image");
  const captionEl = element("lightbox-caption");
  const zoomOutBtn = element<HTMLButtonElement>("lightbox-zoom-out");
  const zoomInBtn = element<HTMLButtonElement>("lightbox-zoom-in");
  const fitBtn = element<HTMLButtonElement>("lightbox-fit");
  const actualBtn = element<HTMLButtonElement>("lightbox-100");
  const doubleBtn = element<HTMLButtonElement>("lightbox-200");
  const zoomLabel = element<HTMLOutputElement>("lightbox-zoom-label");
  const closeBtn = element<HTMLButtonElement>("lightbox-close");

  let mode: ZoomMode = "fit";
  let scale = 1;
  let pan: Point = { x: 0, y: 0 };
  let opener: HTMLElement | null = null;
  let current: LightboxImage | null = null;
  let drag: {
    id: number;
    startX: number;
    startY: number;
    panX: number;
    panY: number;
  } | null = null;
  let moved = false;
  let suppressClick = false;
  let justOpened = false;
  let justOpenedTimer: number | null = null;
  let inertSiblings: HTMLElement[] = [];

  const setBackgroundInert = (inert: boolean) => {
    if (inert) {
      inertSiblings = [];
      for (const child of document.body.children) {
        const el = child as HTMLElement;
        if (
          el === overlay ||
          el.id === "reader-announce" ||
          el.id === "message" ||
          el.inert
        ) {
          continue;
        }
        el.inert = true;
        inertSiblings.push(el);
      }
    } else {
      for (const el of inertSiblings) el.inert = false;
      inertSiblings = [];
    }
  };

  const fittedSize = (): Size => ({
    width:
      imgEl.offsetWidth || imgEl.naturalWidth || current?.naturalWidth || 1,
    height:
      imgEl.offsetHeight || imgEl.naturalHeight || current?.naturalHeight || 1,
  });

  const viewportSize = (): Size => ({
    width: stage.clientWidth || window.innerWidth,
    height: stage.clientHeight || window.innerHeight,
  });

  const naturalSize = (): Size => ({
    width: imgEl.naturalWidth || current?.naturalWidth || fittedSize().width,
    height:
      imgEl.naturalHeight || current?.naturalHeight || fittedSize().height,
  });

  const effectivePercent = (): number => {
    const nat = naturalSize();
    const fit = fittedSize();
    if (nat.width > 0 && fit.width > 0) {
      return Math.round(((fit.width * scale) / nat.width) * 100);
    }
    return Math.round(scale * 100);
  };

  const renderTransform = () => {
    pan = clampPan(pan, fittedSize(), viewportSize(), scale);
    imgEl.style.transform = `translate(${pan.x}px, ${pan.y}px) scale(${scale})`;
    const canPan =
      fittedSize().width * scale > viewportSize().width + 1 ||
      fittedSize().height * scale > viewportSize().height + 1;
    stage.classList.toggle("can-pan", canPan);
    stage.classList.toggle("panning", moved && drag !== null);

    fitBtn.setAttribute("aria-pressed", String(mode === "fit"));
    actualBtn.setAttribute("aria-pressed", String(mode === "100"));
    doubleBtn.setAttribute("aria-pressed", String(mode === "200"));

    const disableOut = scale <= MIN_ZOOM + 0.001;
    const disableIn = scale >= MAX_ZOOM - 0.001;
    // Move focus before disabling the active zoom button so focus stays trapped.
    if (disableOut && document.activeElement === zoomOutBtn) {
      (disableIn ? fitBtn : zoomInBtn).focus();
    } else if (disableIn && document.activeElement === zoomInBtn) {
      (disableOut ? fitBtn : zoomOutBtn).focus();
    }
    zoomOutBtn.disabled = disableOut;
    zoomInBtn.disabled = disableIn;
    zoomLabel.textContent = mode === "fit" ? "Fit" : `${effectivePercent()}%`;
  };

  const setFit = () => {
    mode = "fit";
    scale = 1;
    pan = { x: 0, y: 0 };
    renderTransform();
    announce("Zoom set to fit.");
  };

  const setNaturalFactor = (factor: 1 | 2) => {
    mode = factor === 1 ? "100" : "200";
    scale = scaleForNaturalZoom(naturalSize(), fittedSize(), factor);
    pan = { x: 0, y: 0 };
    renderTransform();
    announce(`Zoom ${effectivePercent()} percent.`);
  };

  const stepZoom = (direction: 1 | -1) => {
    const next = clampZoom(
      direction > 0 ? scale * ZOOM_STEP : scale / ZOOM_STEP,
    );
    if (Math.abs(next - scale) < 0.001) return;
    mode = "custom";
    scale = next;
    renderTransform();
    announce(`Zoom ${effectivePercent()} percent.`);
  };

  const panBy = (dx: number, dy: number) => {
    pan = { x: pan.x + dx, y: pan.y + dy };
    renderTransform();
  };

  const focusables = () =>
    [
      ...overlay.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((el) => !el.closest("[hidden]"));

  const close = () => {
    if (overlay.hidden) return;
    overlay.hidden = true;
    setBackgroundInert(false);
    if (justOpenedTimer !== null) {
      window.clearTimeout(justOpenedTimer);
      justOpenedTimer = null;
    }
    justOpened = false;
    drag = null;
    moved = false;
    suppressClick = false;
    imgEl.removeAttribute("src");
    imgEl.style.transform = "";
    current = null;
    const back = opener;
    opener = null;
    if (back && back.isConnected && !back.closest("[hidden]")) {
      back.focus();
    } else {
      onFallbackFocus();
    }
    announce("Closed illustration viewer.");
  };

  const open = (image: LightboxImage, from?: HTMLElement | null) => {
    if (!isSafeImageUrl(image.src)) return;
    opener = from ?? (document.activeElement as HTMLElement | null);
    current = image;
    mode = "fit";
    scale = 1;
    pan = { x: 0, y: 0 };
    drag = null;
    moved = false;
    suppressClick = false;
    justOpened = true;
    if (justOpenedTimer !== null) window.clearTimeout(justOpenedTimer);
    justOpenedTimer = window.setTimeout(() => {
      justOpened = false;
      justOpenedTimer = null;
    }, OPEN_CLICK_GUARD_MS);

    imgEl.alt = image.alt || image.caption || "Book illustration";
    imgEl.src = image.src;
    if (image.caption) {
      captionEl.textContent = image.caption;
      captionEl.hidden = false;
    } else {
      captionEl.textContent = "";
      captionEl.hidden = true;
    }
    overlay.hidden = false;
    setBackgroundInert(true);
    renderTransform();
    closeBtn.focus();
    announce(
      image.caption
        ? `Opened illustration: ${image.caption}. Use plus and minus to zoom, Escape to close.`
        : "Opened illustration viewer. Use plus and minus to zoom, Escape to close.",
    );
  };

  imgEl.addEventListener("load", () => {
    if (!overlay.hidden) renderTransform();
  });

  zoomOutBtn.addEventListener("click", () => stepZoom(-1));
  zoomInBtn.addEventListener("click", () => stepZoom(1));
  fitBtn.addEventListener("click", setFit);
  actualBtn.addEventListener("click", () => setNaturalFactor(1));
  doubleBtn.addEventListener("click", () => setNaturalFactor(2));
  closeBtn.addEventListener("click", close);

  stage.addEventListener(
    "wheel",
    (event) => {
      if (overlay.hidden) return;
      event.preventDefault();
      if (event.deltaY < 0) stepZoom(1);
      else if (event.deltaY > 0) stepZoom(-1);
    },
    { passive: false },
  );

  stage.addEventListener("dblclick", (event) => {
    if (justOpened) return;
    if (event.target === stage && mode === "fit") {
      close();
      return;
    }
    if (mode === "fit") setNaturalFactor(2);
    else setFit();
  });

  stage.addEventListener("click", (event) => {
    if (justOpened || suppressClick || moved) {
      suppressClick = false;
      moved = false;
      return;
    }
    if (event.target === stage) close();
  });

  stage.addEventListener("pointerdown", (event) => {
    moved = false;
    suppressClick = false;
    if (event.button !== 0) return;
    // Clicking or pressing on the image itself must never close the lightbox.
    if (event.target === imgEl) suppressClick = true;
    if (!stage.classList.contains("can-pan")) return;
    drag = {
      id: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      panX: pan.x,
      panY: pan.y,
    };
    event.preventDefault();
  });

  stage.addEventListener("pointermove", (event) => {
    if (!drag || event.pointerId !== drag.id) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (!moved && Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
    if (!moved) {
      moved = true;
      suppressClick = true;
      try {
        stage.setPointerCapture?.(drag.id);
      } catch {
        // Synthetic or already-ended pointers cannot be captured.
      }
      stage.classList.add("panning");
    }
    pan = { x: drag.panX + dx, y: drag.panY + dy };
    renderTransform();
  });

  const endDrag = (event: PointerEvent) => {
    if (!drag || event.pointerId !== drag.id) return;
    const id = drag.id;
    drag = null;
    if (moved) {
      try {
        stage.releasePointerCapture?.(id);
      } catch {
        // Ignore if capture was never active or already released.
      }
    }
    stage.classList.remove("panning");
  };
  stage.addEventListener("pointerup", endDrag);
  stage.addEventListener("pointercancel", endDrag);
  stage.addEventListener("lostpointercapture", () => {
    drag = null;
    stage.classList.remove("panning");
  });

  window.addEventListener("resize", () => {
    if (!overlay.isConnected || overlay.hidden) return;
    if (mode === "100") {
      scale = scaleForNaturalZoom(naturalSize(), fittedSize(), 1);
    } else if (mode === "200") {
      scale = scaleForNaturalZoom(naturalSize(), fittedSize(), 2);
    }
    renderTransform();
  });

  // Capture keys while open so focus stays trapped and page turns never fire behind it.
  const onKeyDown = (event: KeyboardEvent) => {
    if (!overlay.isConnected || overlay.hidden) return;
    if (event.isComposing || event.keyCode === 229) return;

    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }

    if (event.key === "Tab") {
      const items = focusables();
      if (!items.length) return;
      event.preventDefault();
      event.stopPropagation();
      const idx = items.indexOf(document.activeElement as HTMLElement);
      const next = event.shiftKey
        ? idx <= 0
          ? items.length - 1
          : idx - 1
        : idx < 0 || idx >= items.length - 1
          ? 0
          : idx + 1;
      items[next].focus();
      return;
    }

    if (event.metaKey || event.ctrlKey || event.altKey) return;

    switch (event.key) {
      case "+":
      case "=":
        event.preventDefault();
        event.stopPropagation();
        stepZoom(1);
        break;
      case "-":
      case "_":
        event.preventDefault();
        event.stopPropagation();
        stepZoom(-1);
        break;
      case "0":
        event.preventDefault();
        event.stopPropagation();
        setFit();
        break;
      case "1":
        event.preventDefault();
        event.stopPropagation();
        setNaturalFactor(1);
        break;
      case "2":
        event.preventDefault();
        event.stopPropagation();
        setNaturalFactor(2);
        break;
      case "ArrowLeft":
        event.preventDefault();
        event.stopPropagation();
        panBy(PAN_STEP, 0);
        break;
      case "ArrowRight":
        event.preventDefault();
        event.stopPropagation();
        panBy(-PAN_STEP, 0);
        break;
      case "ArrowUp":
        event.preventDefault();
        event.stopPropagation();
        panBy(0, PAN_STEP);
        break;
      case "ArrowDown":
        event.preventDefault();
        event.stopPropagation();
        panBy(0, -PAN_STEP);
        break;
      default:
        break;
    }
  };
  window.addEventListener("keydown", onKeyDown, true);

  /** Makes non-link illustrations inside a book frame clickable and keyboard-focusable. */
  const watch = (doc: Document) => {
    const prepare = () => {
      for (const node of doc.querySelectorAll<HTMLElement>("img, svg")) {
        const info = node.closest("a[href]") ? null : extractImageInfo(node);
        if (!info) {
          // Clean up attributes if an image finished loading smaller than the threshold.
          if (node.hasAttribute(PREPARED_ATTR)) {
            node.removeAttribute(PREPARED_ATTR);
            node.style.cursor = "";
            node.removeAttribute("tabindex");
            node.removeAttribute("role");
            node.removeAttribute("aria-label");
          }
          continue;
        }
        node.setAttribute(PREPARED_ATTR, "");
        node.style.cursor = "zoom-in";
        if (!node.hasAttribute("tabindex")) node.setAttribute("tabindex", "0");
        if (!node.hasAttribute("role")) node.setAttribute("role", "button");
        if (!node.hasAttribute("aria-label")) {
          node.setAttribute(
            "aria-label",
            info.caption
              ? `Inspect illustration: ${info.caption}`
              : "Inspect illustration",
          );
        }
      }
    };
    prepare();

    // Some images finish decoding after initial load; refresh once they do.
    for (const img of doc.querySelectorAll("img")) {
      if (!img.complete) img.addEventListener("load", prepare, { once: true });
    }

    const interactiveTarget = (target: Element | null): HTMLElement | null =>
      (target?.closest("img, svg") as HTMLElement | null) ??
      (target as HTMLElement | null);

    doc.addEventListener("click", (event) => {
      const sel = doc.getSelection();
      if (sel && !sel.isCollapsed && sel.toString().trim()) return;
      const target = event.target as Element | null;
      const info = extractImageInfo(target);
      if (!info) return;
      event.preventDefault();
      event.stopPropagation();
      open(info, interactiveTarget(target));
    });

    doc.addEventListener("dblclick", (event) => {
      const target = event.target as Element | null;
      const info = extractImageInfo(target, { allowSmall: true });
      if (!info) return;
      event.preventDefault();
      event.stopPropagation();
      open(info, interactiveTarget(target));
    });

    doc.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      const target = event.target as Element | null;
      const info = extractImageInfo(target, { allowSmall: true });
      if (!info) return;
      event.preventDefault();
      event.stopPropagation();
      open(info, interactiveTarget(target));
    });
  };

  return {
    open,
    close,
    isOpen: () => !overlay.hidden,
    watch,
  };
}
