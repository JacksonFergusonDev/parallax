import { isTauri } from "@tauri-apps/api/core";
import { EPUB, type Book, type TocItem } from "foliate-js/epub.js";
import { FootnoteHandler, type FootnoteRender } from "foliate-js/footnotes.js";
import { Overlayer } from "foliate-js/overlayer.js";
import type {
  DrawAnnotation,
  LinkEvent,
  Location,
  ShowAnnotation,
  View,
} from "foliate-js/view.js";
import "foliate-js/view.js";
import {
  bookStyles,
  layoutAttributes,
  paletteOf,
  shownTheme,
  stepFontSize,
} from "./appearance";
import { appTheme, isDark } from "../design/theme";
import { shortcut } from "../platform";
import {
  bookLoader,
  deleteHighlight,
  readerHighlights as loadHighlights,
  onMenuCommand,
  onSettingsPush,
  openedBook,
  type MenuCommand,
  saveHighlight,
  saveLatestPosition,
  saveSettings,
  type Highlight,
  type ReadHighlight,
  type OpenedBook,
} from "./backend";
import type {
  HighlightColor,
  ReaderPlace,
  ReaderPosition,
  ReaderSettings,
} from "../api/bindings";
import { contentsList, markCurrent } from "./contents";
import {
  focusReading,
  keptByControl,
  releaseControl,
  setUpPanels,
  trackFocus,
  type Panels,
} from "./panels";
import { radioGroup } from "../a11y/roving";
import {
  COLOR_VALUES,
  MAX_TEXT,
  asMarkdown,
  boxInWindow,
  highlightList,
  offsetIn,
  placeNear,
} from "./highlights";
import { keyAction, percent, wheelPager, within } from "./paging";
import { onPlace, placeHold, placeTarget } from "./place";
import { chapterMarks, whereabouts } from "./progress";
import { isDefinableSelection, setUpDictionary } from "./dictionary";
import { setUpKeyboardHighlight } from "./keyboardHighlight";
import { setUpLightbox } from "./lightbox";
import { groupItem, searcher, statusText, stepMatch } from "./search";
import { Speaker, nextRate, type SpeechSource } from "./speech";
import "./reader.css";

const OPEN_TIMEOUT_MS = 15_000;
const TURN_TIMEOUT_MS = 8_000;
/** Enough of the page's text to recognise the place by. */
const QUOTE_LENGTH = 120;
/** The slider's steps; fine enough for a long book. */
const SLIDER_STEPS = 1000;

const element = <T extends HTMLElement>(id: string) =>
  document.getElementById(id) as T;

function showMessage(text: string) {
  const message = element("message");
  message.textContent = text;
  message.hidden = false;
}

let announceTimer: number | null = null;
function announce(text: string) {
  const region = element("reader-announce");
  if (!region) return;
  region.textContent = "";
  if (announceTimer !== null) window.clearTimeout(announceTimer);
  announceTimer = window.setTimeout(() => {
    announceTimer = null;
    region.textContent = text;
  }, 60);
}

const nextFrame = () => new Promise((done) => requestAnimationFrame(done));

/** Goes back to where the book was left, by the best route still working. */
async function resume(view: View, position: ReaderPosition | null) {
  try {
    await within(
      view.init({ lastLocation: position?.cfi, showTextStart: true }),
      OPEN_TIMEOUT_MS,
    );
  } catch {
    if (position) await view.goToFraction(position.fraction);
    else await view.goTo(0);
    return;
  }
  if (!position) return;
  await settle(view);
  await within(view.goTo(position.cfi), TURN_TIMEOUT_MS).catch(console.error);
}

/** The page reflows once its fonts and the reader's text size apply, which
 * moves it off where it went, so callers go there again after this. */
async function settle(view: View) {
  const doc = view.renderer.getContents?.()[0]?.doc;
  await within<unknown>(doc?.fonts.ready ?? Promise.resolve(), 2_000).catch(
    () => {},
  );
  await nextFrame();
  await nextFrame();
}

/**
 * Shows `place`, outlining the passage when there is one. Returns the CFI it
 * outlined, to be cleared once the reader moves on. Back goes to `from`.
 */
async function arrive(view: View, place: ReaderPlace, from?: string) {
  if (from) view.history.pushState(from);
  const target = await within(placeTarget(view, place), OPEN_TIMEOUT_MS);
  const show = () =>
    typeof target === "object"
      ? view.goToFraction(target.fraction)
      : view.goTo(target);
  await within<unknown>(show(), OPEN_TIMEOUT_MS);
  await settle(view);
  await within<unknown>(show(), TURN_TIMEOUT_MS).catch(console.error);
  if (typeof target !== "string") return null;
  await view
    .addAnnotation({ value: `${OUTLINE}${target}` })
    .catch(console.error);
  return target;
}

/** The engine's prefix for an outlined passage rather than a highlight. */
const OUTLINE = "foliate-search:";

/** Saves the EPUB location as a section and CFI. */
function positionSaver(sections: { id: string }[]) {
  const save = saveLatestPosition();
  return ({ cfi, fraction, range, section }: Location) => {
    const href = sections[section?.current ?? 0]?.id;
    if (!cfi || !href) return;
    const quote = range?.toString().trim().slice(0, QUOTE_LENGTH) || null;
    save({ href, cfi, fraction, quote });
  };
}

/** Text size, theme and layout, kept on the page and saved as they change.
 * Settings and other readers can change them too, and the app's theme. */
function setUpAppearance(view: View, opened: OpenedBook) {
  let settings = opened.settings;
  let app = opened.appTheme;
  const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
  const choices = document.querySelectorAll<HTMLElement>("[data-setting]");
  const listeners: (() => void)[] = [];
  const theme = () => shownTheme(settings.theme, app, systemDark.matches);
  const styles = () => bookStyles(settings, theme());
  const apply = () => {
    const { background, text, link } = paletteOf(theme());
    const { style } = document.documentElement;
    style.setProperty("--page", background);
    style.setProperty("--ink", text);
    style.setProperty("--link", link);
    style.setProperty("--accent", link);
    style.colorScheme = isDark(theme()) ? "dark" : "light";
    document.documentElement.dataset.theme = theme();
    for (const [name, value] of Object.entries(layoutAttributes(settings))) {
      if (view.renderer.getAttribute(name) !== value)
        view.renderer.setAttribute(name, value);
    }
    view.renderer.setStyles?.(styles());
    element("size").textContent = `${settings.fontSize}%`;
    for (const choice of choices) {
      const key = choice.dataset.setting as keyof ReaderSettings;
      const on = String(settings[key]) === choice.dataset.value;
      choice.setAttribute("aria-checked", String(on));
    }
    for (const listener of listeners) listener();
  };
  const change = (next: Partial<ReaderSettings>) => {
    settings = { ...settings, ...next };
    apply();
    saveSettings(settings).catch(console.error);
  };
  const resize = (direction: 1 | -1) =>
    change({ fontSize: stepFontSize(settings.fontSize, direction) });

  systemDark.addEventListener("change", apply);
  onSettingsPush((push) => {
    if (push.settings) settings = { ...settings, ...push.settings };
    if (push.appTheme) app = appTheme(push.appTheme);
    apply();
  });
  element("smaller").addEventListener("click", () => resize(-1));
  element("larger").addEventListener("click", () => resize(1));
  for (const choice of choices) {
    choice.addEventListener("click", () =>
      change({ [choice.dataset.setting!]: choice.dataset.value }),
    );
  }
  apply();
  return {
    resize,
    styles,
    settings: () => settings,
    change,
    scrolled: () => settings.flow === "scrolled",
    /** Calls `listener` whenever the appearance changes. */
    onChange: (listener: () => void) => listeners.push(listener),
  };
}

/** The search panel, and stepping through its matches with ⌘G. */
function setUpSearch(view: View, panels: Panels, go: (target: string) => void) {
  const query = element<HTMLInputElement>("query");
  const wholeWords = element<HTMLInputElement>("whole-words");
  const matchCase = element<HTMLInputElement>("match-case");
  const matchAccents = element<HTMLInputElement>("match-accents");
  const status = element("search-status");
  const results = element("results");
  let buttons: HTMLButtonElement[] = [];
  let current = -1;

  const show = (index: number) => {
    if (index < 0) return;
    buttons[current]?.classList.remove("current");
    buttons[current]?.removeAttribute("aria-current");
    current = index;
    const button = buttons[index];
    button.classList.add("current");
    button.setAttribute("aria-current", "true");
    button.scrollIntoView({ block: "nearest" });
    go(button.dataset.cfi!);
  };
  const search = searcher(view, {
    // Screen readers hear "Searching…" once, not every percentage.
    progress: (fraction) => {
      let share = status.querySelector("span");
      if (!share) {
        status.textContent = "Searching… ";
        share = document.createElement("span");
        share.setAttribute("aria-hidden", "true");
        status.append(share);
      }
      share.textContent = percent(fraction);
    },
    group: (group) => {
      const item = groupItem(group, (_, button) => {
        show(buttons.indexOf(button));
        panels.close();
        focusReading();
      });
      buttons.push(...item.querySelectorAll("button"));
      results.append(item);
    },
    done: (count, capped) => (status.textContent = statusText(count, capped)),
  });
  const reset = () => {
    results.replaceChildren();
    buttons = [];
    current = -1;
    status.textContent = "";
  };
  const start = () => {
    reset();
    search
      .search(query.value, {
        matchWholeWords: wholeWords.checked,
        matchCase: matchCase.checked,
        matchDiacritics: matchAccents.checked,
      })
      .catch((error) => (status.textContent = `Search failed. ${error}`));
  };

  element("search")
    .querySelector("form")!
    .addEventListener("submit", (event) => {
      event.preventDefault();
      start();
    });
  for (const option of [wholeWords, matchCase, matchAccents])
    option.addEventListener("change", start);
  // Clearing the field, by hand or with its × button, clears the highlights.
  query.addEventListener("input", () => {
    if (!query.value) {
      search.clear();
      reset();
    }
  });

  return {
    find: () => {
      panels.open("search");
      query.focus();
      query.select();
    },
    step: (direction: 1 | -1) =>
      show(stepMatch(buttons.length, current, direction)),
  };
}

/** Each section's chapter title, from the nearest contents entry before it. */
function chapterTitles(view: View, book: Book) {
  const starts: { index: number; label: string }[] = [];
  const walk = (items: TocItem[]) => {
    for (const item of items) {
      const index = view.resolveNavigation(item.href)?.index;
      if (typeof index === "number" && index >= 0)
        starts.push({ index, label: item.label.trim() });
      if (item.subitems) walk(item.subitems);
    }
  };
  walk(book.toc ?? []);
  const topLevel = (book.toc ?? [])
    .map((item) => view.resolveNavigation(item.href)?.index)
    .filter(
      (index): index is number => typeof index === "number" && index >= 0,
    );
  return {
    of(section: number) {
      let label = "";
      for (const start of starts)
        if (start.index <= section && start.index >= 0) label = start.label;
      return label;
    },
    topLevel,
    /** Flattened TOC starts (including nested chapters under Parts) for chapter reading-time bounds. */
    allStarts: starts.map((start) => start.index),
  };
}

/** The footer: back, chapter, page and time left, and the slider. */
function setUpFooter(
  view: View,
  book: Book,
  sections: OpenedBook["sections"],
  go: (turn: () => Promise<unknown>) => void,
  moved: () => void,
) {
  const back = element<HTMLButtonElement>("back");
  const slider = element<HTMLInputElement>("slider");
  const progress = element("progress");
  let sliding = false;
  let lastSection: { index: number; fraction: number } | null = null;

  const history = view.history;
  const updateBack = () => (back.hidden = !history.canGoBack);
  history.addEventListener("index-change", updateBack);
  const goBack = () => {
    moved();
    history.back();
  };
  const goForward = () => {
    moved();
    history.forward();
  };
  back.addEventListener("click", goBack);

  const marks = element("marks");
  const titles = chapterTitles(view, book);
  const sectionFractions = view.getSectionFractions();
  marks.replaceChildren(
    ...chapterMarks(titles.topLevel, sectionFractions).map((at) => {
      const mark = document.createElement("span");
      mark.style.left = `${at * 100}%`;
      return mark;
    }),
  );

  slider.addEventListener("input", () => {
    sliding = true;
    progress.textContent = percent(Number(slider.value) / SLIDER_STEPS);
    slider.setAttribute("aria-valuetext", progress.textContent);
  });
  slider.addEventListener("change", () => {
    sliding = false;
    const fraction = Number(slider.value) / SLIDER_STEPS;
    go(() => view.goToFraction(fraction));
  });

  const renderProgress = (
    parts: { text: string; className?: string }[],
    tooltip: string,
  ) => {
    const nodes: HTMLElement[] = [];
    for (const [idx, part] of parts.entries()) {
      if (idx > 0) {
        const sep = document.createElement("span");
        sep.className =
          part.className === "progress-book"
            ? "progress-sep progress-book-sep"
            : part.className === "progress-percent" &&
                parts[idx - 1]?.className === "progress-chapter"
              ? "progress-sep progress-chapter-sep"
              : "progress-sep";
        sep.setAttribute("aria-hidden", "true");
        sep.textContent = "·";
        nodes.push(sep);
      }
      const span = document.createElement("span");
      if (part.className) span.className = part.className;
      span.textContent = part.text;
      nodes.push(span);
    }
    progress.replaceChildren(...nodes);
    progress.title = tooltip;
  };

  return {
    titles,
    back: goBack,
    forward: goForward,
    setSectionFraction(index: number, fraction: number) {
      if (Number.isFinite(fraction)) lastSection = { index, fraction };
    },
    show(location: Location) {
      element("chapter").textContent = location.tocItem?.label ?? "";
      const currentIndex = location.section?.current;
      const currentHref =
        typeof currentIndex === "number"
          ? book.sections[currentIndex]?.id
          : undefined;
      const matchedSectionFraction =
        lastSection && lastSection.index === currentIndex
          ? lastSection.fraction
          : undefined;
      const info = whereabouts(
        location,
        sections?.length
          ? {
              sections,
              chapterStarts: titles.allStarts,
              sectionFractions,
              sectionFraction: matchedSectionFraction,
              currentHref,
            }
          : undefined,
      );
      const parts: { text: string; className?: string }[] = [];
      if (info.page)
        parts.push({ text: info.page, className: "progress-page" });
      if (info.chapterLeft) {
        parts.push({ text: info.chapterLeft, className: "progress-chapter" });
      }
      if (info.bookLeft) {
        parts.push({ text: info.bookLeft, className: "progress-book" });
      }
      parts.push({
        text: percent(location.fraction),
        className: "progress-percent",
      });
      const tooltip = [info.chapterPages, info.bookLeft, info.bookPages]
        .filter(Boolean)
        .join(" · ");
      renderProgress(parts, tooltip);
      const spoken = [
        info.page,
        info.chapterLeft,
        info.bookLeft,
        percent(location.fraction),
      ]
        .filter(Boolean)
        .join(", ");
      slider.setAttribute("aria-valuetext", spoken);
      if (!sliding)
        slider.value = String(
          Math.round(
            Math.min(Math.max(location.fraction, 0), 1) * SLIDER_STEPS,
          ),
        );
      updateBack();
    },
  };
}

/** Notes that pop up over the page instead of sending the reader away. */
function setUpFootnotes(
  view: View,
  book: Book,
  styles: () => string,
  go: (target: string) => void,
  onFrame: (doc: Document) => void,
) {
  const handler = new FootnoteHandler();
  const box = element("footnote");
  const body = element("footnote-body");
  let shown: View | null = null;
  let href = "";
  let from: HTMLElement | null = null;

  const close = () => {
    if (box.hidden) return;
    if (box.contains(document.activeElement)) from?.focus();
    box.hidden = true;
    shown?.close();
    shown = null;
    body.replaceChildren();
  };
  handler.addEventListener("before-render", (event) => {
    const { view: note } = (event as CustomEvent<{ view: View }>).detail;
    // In the page before it renders, so it has a size to lay out in.
    shown?.close();
    shown = note;
    element("footnote-title").textContent = "Note";
    body.replaceChildren(note);
    if (box.hidden) from = document.activeElement as HTMLElement | null;
    box.hidden = false;
    element("footnote-close").focus();
    // Just the note: no neighbouring sections above or below it.
    note.renderer.setAttribute("flow", "scrolled");
    note.renderer.setAttribute("no-continuous-scroll", "");
    note.renderer.setAttribute("no-preload", "");
    note.renderer.setAttribute("gap", "4%");
    note.renderer.setStyles?.(styles());
    note.addEventListener("external-link", (e) => e.preventDefault());
    // A link inside the note goes in the book, not in the little window.
    note.addEventListener("link", (e) => {
      e.preventDefault();
      close();
      focusReading();
      go((e as CustomEvent<LinkEvent>).detail.href);
    });
    note.addEventListener("load", (e) =>
      onFrame((e as CustomEvent<{ doc: Document }>).detail.doc),
    );
  });
  handler.addEventListener("render", (event) => {
    const detail = (event as CustomEvent<FootnoteRender>).detail;
    href = detail.href;
    element("footnote-title").textContent =
      detail.type === "endnote" ? "Endnote" : "Note";
  });
  view.addEventListener("link", (event) => {
    const { href: target } = (event as CustomEvent<LinkEvent>).detail;
    handler.handle(book, event)?.catch((error) => {
      // It looked like a note but wasn't one to show: just follow it.
      console.warn(error);
      close();
      go(target);
    });
  });
  element("footnote-close").addEventListener("click", close);
  element("footnote-go").addEventListener("click", () => {
    close();
    focusReading();
    go(href);
  });
  return { close, isOpen: () => !box.hidden };
}

type MarkerTarget =
  | { kind: "new"; range: Range; index: number }
  | { kind: "existing"; highlight: Highlight; range?: Range };

/** Highlights and notes: on the page, in their panel, and stored by Rust. */
async function setUpHighlights(
  view: View,
  opened: OpenedBook,
  book: Book,
  titles: { of(section: number): string },
  go: (target: string) => void,
  readFrom: (range: Range) => void,
  showNotes: () => void,
  defineSelection: (
    text: string,
    near: ReturnType<typeof boxInWindow>,
    opener: HTMLElement | null,
  ) => void,
  onOpenMarker: () => void,
) {
  let list: ReadHighlight[] = await loadHighlights().catch((error) => {
    console.error(error);
    return [];
  });
  const byCfi = () => new Map(list.map((h) => [h.cfi, h]));
  let index = byCfi();
  const sectionOf = (cfi: string) => {
    try {
      return view.resolveCFI(cfi).index;
    } catch {
      return -1;
    }
  };
  const chapterOf = (h: ReadHighlight) => titles.of(sectionOf(h.cfi));

  const marker = element("marker");
  const defineButton = element("marker-define");
  const noteForm = element<HTMLFormElement>("note-form");
  const noteField = element<HTMLTextAreaElement>("note");
  const removeButton = element("marker-remove");
  const status = element("notes-status");
  let target: MarkerTarget | null = null;
  /** A click that opened the toolbar mustn't also close it. */
  let justOpened = false;

  view.addEventListener("draw-annotation", (event) => {
    const { draw, annotation } = (event as CustomEvent<DrawAnnotation>).detail;
    const highlight = index.get(annotation.value);
    if (highlight)
      draw(Overlayer.highlight, { color: COLOR_VALUES[highlight.color] });
  });
  view.addEventListener("create-overlay", (event) => {
    const { index: section } = (event as CustomEvent<{ index: number }>).detail;
    for (const h of list)
      if (sectionOf(h.cfi) === section)
        view.addAnnotation({ value: h.cfi }).catch(console.error);
  });

  const renderList = () => {
    const holder = element("notes-list");
    if (!list.length) {
      status.textContent =
        "Select text on the page, or press H to highlight with the keyboard.";
      holder.replaceChildren();
      return;
    }
    status.textContent =
      list.length === 1 ? "1 highlight" : `${list.length} highlights`;
    holder.replaceChildren(
      highlightList(list, chapterOf, (h) => {
        closeMarker();
        focusReading();
        go(h.cfi);
      }),
    );
  };

  const clearSelections = () => {
    for (const { doc } of view.renderer.getContents?.() ?? [])
      doc.getSelection()?.removeAllRanges();
  };

  const closeMarker = () => {
    marker.hidden = true;
    noteForm.hidden = true;
    target = null;
  };

  const openMarker = (
    next: MarkerTarget,
    near: ReturnType<typeof boxInWindow>,
  ) => {
    onOpenMarker();
    target = next;
    justOpened = true;
    setTimeout(() => (justOpened = false));
    const color = next.kind === "existing" ? next.highlight.color : null;
    for (const swatch of marker.querySelectorAll<HTMLElement>("[data-color]"))
      swatch.setAttribute(
        "aria-pressed",
        String(swatch.dataset.color === color),
      );
    removeButton.hidden = next.kind !== "existing";
    const selectedText =
      next.kind === "new" ? next.range.toString() : next.highlight.text;
    defineButton.hidden = !isDefinableSelection(selectedText);
    noteForm.hidden = true;
    marker.hidden = false;
    place(near);
  };
  let lastNear: ReturnType<typeof boxInWindow> | null = null;
  const place = (near: ReturnType<typeof boxInWindow>) => {
    lastNear = near;
    const { left, top } = placeNear(
      near,
      { width: marker.offsetWidth, height: marker.offsetHeight },
      { width: window.innerWidth, height: window.innerHeight },
    );
    marker.style.left = `${left}px`;
    marker.style.top = `${top}px`;
  };

  const replace = (saved: Highlight) => {
    list = [...list.filter((h) => !("id" in h) || h.id !== saved.id), saved];
    index = byCfi();
    view.addAnnotation({ value: saved.cfi }).catch(console.error);
    renderList();
  };

  const create = async (
    range: Range,
    section: number,
    color: HighlightColor,
  ) => {
    const cfi = view.getCFI(section, range);
    const existing = index.get(cfi);
    if (existing && "id" in existing) return update(existing, { color });
    const fractions = view.getSectionFractions();
    const start = fractions[section] ?? 0;
    const end = fractions[section + 1] ?? start;
    const saved = await saveHighlight({
      cfi,
      href: book.sections[section]?.id ?? "",
      fraction: start + (end - start) * offsetIn(range),
      text: range.toString().slice(0, MAX_TEXT),
      note: null,
      color,
    });
    clearSelections();
    replace(saved);
    return saved;
  };
  const update = async (h: Highlight, changes: Partial<Highlight>) => {
    const { cfi, href, fraction, text, note, color } = { ...h, ...changes };
    const saved = await saveHighlight(
      { cfi, href, fraction, text, note, color },
      h.id,
    );
    replace(saved);
    return saved;
  };
  const remove = async (h: Highlight) => {
    await deleteHighlight(h.id);
    list = list.filter((x) => !("id" in x) || x.id !== h.id);
    index = byCfi();
    if (index.has(h.cfi))
      view.addAnnotation({ value: h.cfi }).catch(console.error);
    else view.deleteAnnotation({ value: h.cfi }).catch(console.error);
    renderList();
  };
  const failed = (error: unknown) => {
    console.error(error);
    showMessage(`That highlight couldn't be saved. ${error}`);
    setTimeout(() => (element("message").hidden = true), 4_000);
  };

  /** The highlight the toolbar is for, made now if it's a fresh selection. */
  const current = async (color: HighlightColor = "yellow") => {
    if (!target) return null;
    if (target.kind === "existing") return target.highlight;
    const saved = await create(target.range, target.index, color);
    target = { kind: "existing", highlight: saved };
    return saved;
  };

  for (const swatch of marker.querySelectorAll<HTMLElement>("[data-color]")) {
    swatch.addEventListener("click", async () => {
      const color = swatch.dataset.color as HighlightColor;
      try {
        if (target?.kind === "existing")
          await update(target.highlight, { color });
        else await current(color);
        closeMarker();
      } catch (error) {
        failed(error);
      }
    });
  }
  defineButton.addEventListener("click", () => {
    if (!target) return;
    const text =
      target.kind === "new" ? target.range.toString() : target.highlight.text;
    const near = lastNear ?? (target.range ? boxInWindow(target.range) : null);
    closeMarker();
    if (near && isDefinableSelection(text)) {
      defineSelection(text, near, null);
    }
  });
  element("marker-note").addEventListener("click", async () => {
    try {
      const h = await current();
      if (!h) return;
      removeButton.hidden = false;
      noteField.value = h.note ?? "";
      noteForm.hidden = false;
      // Taller now, so it may no longer fit above the text.
      if (lastNear) place(lastNear);
      noteField.focus();
    } catch (error) {
      failed(error);
    }
  });
  element("marker-speak").addEventListener("click", () => {
    const range = target?.range;
    closeMarker();
    clearSelections();
    if (range) readFrom(range);
  });
  removeButton.addEventListener("click", async () => {
    if (target?.kind !== "existing") return;
    const h = target.highlight;
    closeMarker();
    await remove(h).catch(failed);
  });
  noteForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (target?.kind !== "existing") return;
    const h = target.highlight;
    closeMarker();
    await update(h, { note: noteField.value.trim() || null }).catch(failed);
  });
  element("note-cancel").addEventListener("click", closeMarker);

  view.addEventListener("show-annotation", (event) => {
    const { value, range } = (event as CustomEvent<ShowAnnotation>).detail;
    const highlight = index.get(value);
    if (!highlight) return;
    if ("id" in highlight)
      openMarker({ kind: "existing", highlight, range }, boxInWindow(range));
    else showNotes();
  });

  element("copy-notes").addEventListener("click", async () => {
    const text = asMarkdown(opened.title, list, chapterOf);
    status.textContent = (await copy(text))
      ? `Copied ${list.length === 1 ? "1 highlight" : `${list.length} highlights`}`
      : "Couldn't copy";
  });

  renderList();
  return {
    renderList,
    close: closeMarker,
    isOpen: () => !marker.hidden,
    /** Creates a highlight through the standard CFI/storage pipeline. */
    createHighlight: create,
    reportError: failed,
    /** Creates a highlight and opens the note editor focused for typing. */
    async createWithNote(range: Range, section: number, color: HighlightColor) {
      try {
        const near = boxInWindow(range);
        const saved = await create(range, section, color);
        openMarker({ kind: "existing", highlight: saved, range }, near);
        removeButton.hidden = false;
        noteField.value = saved.note ?? "";
        noteForm.hidden = false;
        place(near);
        noteField.focus();
      } catch (error) {
        failed(error);
      }
    },
    /** Watches a page's frame for selections. */
    watch(doc: Document, section: number) {
      doc.addEventListener("pointerup", () =>
        setTimeout(() => {
          const selection = doc.getSelection();
          if (
            !selection ||
            selection.isCollapsed ||
            !selection.toString().trim()
          )
            return;
          const range = selection.getRangeAt(0);
          openMarker(
            { kind: "new", range, index: section },
            boxInWindow(range),
          );
        }),
      );
    },
    /** A click on the page closes the toolbar, unless it opened it. */
    pageClicked(doc: Document) {
      if (justOpened || marker.hidden) return;
      if (doc.getSelection()?.isCollapsed === false) return;
      closeMarker();
    },
  };
}

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const field = document.createElement("textarea");
    field.value = text;
    document.body.append(field);
    field.select();
    const done = document.execCommand("copy");
    field.remove();
    return done;
  }
}

/** Read aloud, following along on the page, at the saved voice and speed. */
function setUpSpeech(
  view: View,
  book: Book,
  appearance: ReturnType<typeof setUpAppearance>,
  moved: () => void,
) {
  const listen = element("listen");
  const markerSpeak = element("marker-speak");
  const bar = element("speech");
  const toggle = element("speech-toggle");
  const rate = element("speech-rate");
  if (!("speechSynthesis" in window) || !window.speechSynthesis) {
    listen.hidden = true;
    markerSpeak.hidden = true;
    return { readFrom: () => {}, stop: () => {}, toggle: () => {} };
  }
  // Chromium / WebView2 populates system voices asynchronously after the first
  // getVoices() call; warm the list now so voices are ready on Play.
  window.speechSynthesis.getVoices?.();
  window.speechSynthesis.addEventListener?.("voiceschanged", () => {
    window.speechSynthesis.getVoices?.();
  });
  let from: Range | null = null;
  const follow = (range: Range) => {
    moved();
    view.renderer.scrollToAnchor(range, true).catch(console.error);
  };
  const init = () => view.initTTS("sentence", undefined, follow);
  const source: SpeechSource = {
    async start() {
      await init();
      const tts = view.tts;
      if (!tts) return undefined;
      const start = from ?? view.lastLocation?.range ?? null;
      from = null;
      if (start) {
        try {
          const ssml = tts.from(start);
          if (ssml) return ssml;
        } catch {
          // A range from another section's page; start this one instead.
        }
      }
      return tts.start();
    },
    resume: () => view.tts?.resume(),
    async next() {
      let ssml = view.tts?.next();
      for (let i = 0; ssml === undefined && i < book.sections.length; i++) {
        const before = view.renderer.primaryIndex;
        await view.renderer.nextSection();
        if (view.renderer.primaryIndex === before) return undefined;
        await init();
        ssml = view.tts?.start();
      }
      return ssml;
    },
    mark: (name) => void view.tts?.setMark(name),
    stopped: () => {
      for (const { doc } of view.renderer.getContents?.() ?? [])
        doc.getSelection()?.removeAllRanges();
    },
  };
  const speaker = new Speaker(source, (state) => {
    listen.setAttribute("aria-pressed", String(state !== "stopped"));
    bar.hidden = state === "stopped";
    toggle.textContent = state === "playing" ? "Pause" : "Play";
  });
  const applySaved = () => {
    const { speechRate, voice } = appearance.settings();
    if (speaker.rate !== speechRate / 100) speaker.setRate(speechRate / 100);
    speaker.voiceURI = voice;
    rate.textContent = `${speaker.rate}×`;
  };
  applySaved();
  appearance.onChange(applySaved);
  const toggleSpeech = () => {
    if (speaker.state === "stopped") void speaker.play();
    else speaker.stop();
  };
  listen.addEventListener("click", toggleSpeech);
  toggle.addEventListener("click", () => {
    if (speaker.state === "playing") speaker.pause();
    else void speaker.play();
  });
  rate.addEventListener("click", () => {
    appearance.change({
      speechRate: Math.round(nextRate(speaker.rate) * 100),
    });
  });
  element("speech-stop").addEventListener("click", () => speaker.stop());
  window.addEventListener("pagehide", () => speaker.stop());
  return {
    readFrom(range: Range) {
      speaker.stop();
      from = range;
      void speaker.play();
    },
    stop: () => speaker.stop(),
    toggle: toggleSpeech,
  };
}

async function read(opened: OpenedBook) {
  document.title = opened.title;
  element("title").textContent = opened.title;

  const book = await new EPUB(bookLoader(opened.entries)).init();
  const view = document.createElement("foliate-view") as View;
  element("book").append(view);
  await view.open(book);

  // Made once the frames' listeners are ready; page turns close overlays.
  const marks: { current?: Awaited<ReturnType<typeof setUpHighlights>> } = {};
  const dictionary = setUpDictionary({
    announce,
    onFallbackFocus: focusReading,
  });
  const lightbox = setUpLightbox({
    announce,
    onFallbackFocus: focusReading,
  });
  const kbHighlight: {
    current?: ReturnType<typeof setUpKeyboardHighlight>;
  } = {};
  // After opening at a place, nothing is saved until the reader moves on.
  let outlined: string | null = null;
  const hold = placeHold(() => {
    if (outlined)
      view
        .deleteAnnotation({ value: `${OUTLINE}${outlined}` })
        .catch(console.error);
    outlined = null;
  });
  const turnWith = (turn: () => Promise<unknown>) => {
    hold.release();
    marks.current?.close();
    dictionary.close();
    kbHighlight.current?.close();
    within(turn(), TURN_TIMEOUT_MS).catch(console.error);
  };
  const go = (target: string) => turnWith(() => view.goTo(target));
  const next = () => turnWith(() => view.next());
  const previous = () => turnWith(() => view.prev());

  const appearance = setUpAppearance(view, opened);
  const panels = setUpPanels((name) => {
    if (name === "search") element("query").focus();
    if (name === "notes") marks.current?.renderList();
  });
  const finder = setUpSearch(view, panels, go);
  const footer = setUpFooter(
    view,
    book,
    opened.sections,
    turnWith,
    hold.release,
  );
  const speech = setUpSpeech(view, book, appearance, hold.release);

  /** Closes every open overlay when navigating to a new passage. */
  const closeAll = () => {
    lightbox.close();
    dictionary.close();
    kbHighlight.current?.close();
    panels.close();
    marks.current?.close();
    footnotes.close();
  };

  /** Closes only the topmost open layer on Escape. */
  const closeTopLayer = () => {
    if (lightbox.isOpen()) {
      lightbox.close();
      return;
    }
    if (dictionary.isOpen()) {
      dictionary.close();
      return;
    }
    if (kbHighlight.current?.isOpen()) {
      kbHighlight.current.cancel();
      return;
    }
    if (marks.current?.isOpen()) {
      marks.current.close();
      return;
    }
    if (footnotes.isOpen()) {
      footnotes.close();
      return;
    }
    panels.close();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229) return;
    if (lightbox.isOpen()) return;
    if (dictionary.handleKey(event)) return;
    if (dictionary.isOpen()) return;
    if (kbHighlight.current?.handleKey(event)) return;

    const actions = {
      left: () => turnWith(() => view.goLeft()),
      right: () => turnWith(() => view.goRight()),
      next,
      previous,
      larger: () => appearance.resize(1),
      smaller: () => appearance.resize(-1),
      close: closeTopLayer,
      find: finder.find,
      findNext: () => finder.step(1),
      findPrevious: () => finder.step(-1),
      back: footer.back,
      forward: footer.forward,
      highlight: () => {
        panels.close();
        marks.current?.close();
        dictionary.close();
        kbHighlight.current?.start();
      },
    };
    const target = event.target as HTMLElement | null;
    const typing = !!target?.closest?.("input, textarea, select");
    const action = keyAction({
      key: event.key,
      shiftKey: event.shiftKey,
      metaKey: event.metaKey,
      ctrlKey: event.ctrlKey,
      altKey: event.altKey,
      typing,
    });
    if (!action || keptByControl(action, event.key, target)) return;
    event.preventDefault();
    releaseControl(event.key, target);
    actions[action]();
  };
  const pageWheel = wheelPager((direction) =>
    direction > 0 ? next() : previous(),
  );
  // Scrolling the text scrolls it; only pages turn on a scroll gesture.
  const onWheel = (event: WheelEvent) => {
    if (lightbox.isOpen()) return;
    if (!appearance.scrolled()) pageWheel(event);
  };
  const onFrame = (doc: Document) => {
    trackFocus(doc);
    doc.addEventListener("keydown", onKey);
  };

  const footnotes = setUpFootnotes(view, book, appearance.styles, go, onFrame);
  const highlights = await setUpHighlights(
    view,
    opened,
    book,
    footer.titles,
    go,
    speech.readFrom,
    () => panels.open("notes"),
    (text, near, opener) => dictionary.open(text, near, opener),
    () => {
      dictionary.close();
      kbHighlight.current?.close();
    },
  );
  marks.current = highlights;

  kbHighlight.current = setUpKeyboardHighlight({
    getPage: () => {
      const contents = view.renderer.getContents?.() ?? [];
      return (
        contents.find((c) => c.index === view.renderer.primaryIndex) ??
        contents[0] ??
        null
      );
    },
    onSave: async (range, section, color) => {
      await highlights.createHighlight(range, section, color);
    },
    onSaveWithNote: async (range, section, color) => {
      await highlights.createWithNote(range, section, color);
    },
    onDefine: (text, near, opener) => dictionary.open(text, near, opener),
    announce,
    onExitFocus: focusReading,
    onError: (error) => highlights.reportError(error),
  });

  element("start-keyboard-highlight").addEventListener("click", () => {
    panels.close();
    kbHighlight.current?.start(element("notes-button"));
  });

  document.addEventListener("pointerdown", (event) => {
    const target = event.target as Node | null;
    if (dictionary.isOpen() && !dictionary.contains(target)) {
      dictionary.pageClicked();
    }
  });

  window.addEventListener("keydown", onKey);
  // Menu bar commands, sent by the app to the reader in front.
  onMenuCommand((command) => {
    if (lightbox.isOpen()) return;
    const run: Record<MenuCommand, () => void> = {
      "edit.find": finder.find,
      "book.larger": () => appearance.resize(1),
      "book.smaller": () => appearance.resize(-1),
      "book.contents": () => panels.open("contents"),
      "book.notes": () => panels.open("notes"),
      "book.listen": () => speech.toggle(),
      "book.back": footer.back,
      "book.forward": footer.forward,
    };
    run[command]?.();
  });
  window.addEventListener("wheel", onWheel, { passive: true });
  element("prev").addEventListener("click", () =>
    turnWith(() => view.goLeft()),
  );
  element("next").addEventListener("click", () =>
    turnWith(() => view.goRight()),
  );

  // A link in the book that wasn't shown as a note.
  view.addEventListener("link", (event) => {
    if (!event.defaultPrevented) hold.release();
  });
  // Scrolled text moves by itself when it reflows, so it only counts as
  // moving once the reader has touched it.
  let touched = false;
  const touch = () => (touched = true);
  for (const type of ["wheel", "pointerdown"])
    element("book").addEventListener(type, touch, { passive: true });

  // Pages are in frames of their own, whose events don't reach this window.
  view.addEventListener("load", (event) => {
    const { doc, index } = (
      event as CustomEvent<{ doc: Document; index: number }>
    ).detail;
    onFrame(doc);
    doc.addEventListener("wheel", onWheel, { passive: true });
    for (const type of ["wheel", "pointerdown", "keydown"])
      doc.addEventListener(type, touch, { passive: true });
    doc.addEventListener("click", () => {
      panels.close();
      footnotes.close();
      dictionary.pageClicked();
      kbHighlight.current?.close();
      highlights.pageClicked(doc);
    });
    highlights.watch(doc, index);
    lightbox.watch(doc);
  });
  // No opening the web from a book. Cancelling stops the engine doing so.
  view.addEventListener("external-link", (event) => event.preventDefault());

  const toc = element("toc");
  toc.replaceChildren(
    contentsList(book.toc ?? [], (href) => {
      panels.close();
      focusReading();
      go(href);
    }),
  );

  const saver = positionSaver(book.sections);
  const remember = (location: Location) => {
    if (!hold.held()) saver(location);
  };
  const visit = async (place: ReaderPlace, from?: string) => {
    closeAll();
    speech.stop();
    hold.release();
    hold.hold();
    touched = false;
    outlined = await arrive(view, place, from);
  };
  if (opened.place) {
    await visit(opened.place, opened.position?.cfi).catch(async (error) => {
      console.error(error);
      hold.release();
      await resume(view, opened.position);
    });
  } else {
    await resume(view, opened.position);
  }
  const show = (location: Location) => {
    footer.show(location);
    markCurrent(toc, location.tocItem?.href)?.scrollIntoView({
      block: "nearest",
    });
  };
  view.addEventListener("relocate", (event) => {
    const location = (event as CustomEvent<Location>).detail;
    show(location);
    remember(location);
  });
  view.renderer.addEventListener("relocate", (event) => {
    const { reason, index, fraction } = (
      event as CustomEvent<{
        reason: string;
        index?: number;
        fraction?: number;
      }>
    ).detail;
    if (typeof index === "number" && typeof fraction === "number") {
      footer.setSectionFraction(index, fraction);
      // Re-sync footer immediately so estimates never lag a page turn behind
      // view.#onRelocate (which runs before this listener on view.renderer).
      if (view.lastLocation) footer.show(view.lastLocation);
    }
    // A swipe, or scrolling by hand; turns made here are released already.
    if (reason !== "snap" && !(reason === "scroll" && touched)) return;
    if (hold.release() && view.lastLocation) remember(view.lastLocation);
  });
  if (view.lastLocation) show(view.lastLocation);

  // Later requests for this window, one at a time.
  let visiting = Promise.resolve();
  onPlace((place) => {
    visiting = visiting
      .then(() => visit(place, view.lastLocation?.cfi))
      .catch(console.error);
  });
}

async function start() {
  element("find").title = `Search (${shortcut("F")})`;
  element("back").title = `Back to where you were (${shortcut("[")})`;
  for (const group of document.querySelectorAll<HTMLElement>(
    '[role="radiogroup"]',
  ))
    radioGroup(group);
  if (import.meta.env.DEV && !isTauri()) {
    const { installMockReader } = await import("./mockReader");
    installMockReader();
  }
  try {
    const opened = await openedBook();
    if (opened.comic) {
      const { readComic } = await import("./comic");
      await readComic(opened, opened.comic);
    } else {
      await read(opened);
    }
  } catch (error) {
    console.error(error);
    showMessage(`This book can't be opened. ${error}`);
  }
}

start();
