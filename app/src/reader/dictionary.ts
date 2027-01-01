// Offline English dictionary popover in the reader chrome.
// Runs outside the sandboxed publisher iframe and queries Rust via `defineWord`.
import { defineWord } from "./backend";
import type {
  DictionaryEntry,
  DictionaryLookup,
  PartOfSpeech,
} from "../api/bindings";
import { placeNear } from "./highlights";
import { focusInto } from "./panels";

const MAX_DEFINE_CHARS = 48;
const MAX_DEFINE_WORDS = 3;
const INITIAL_SENSES_PER_POS = 3;
const SCROLL_STEP_PX = 48;

const POS_LABELS: Record<PartOfSpeech, string> = {
  noun: "Noun",
  verb: "Verb",
  adjective: "Adjective",
  adverb: "Adverb",
};

export interface SelectionBox {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Whether a selection looks like a single word or short 1 to 3 word phrase. */
export function isDefinableSelection(text: string): boolean {
  const cleaned = text.replace(/\s+/g, " ").trim();
  if (!cleaned || cleaned.length > MAX_DEFINE_CHARS) return false;
  if (!/\p{L}/u.test(cleaned)) return false;
  const words = cleaned.split(" ").filter((token) => /\p{L}/u.test(token));
  return words.length >= 1 && words.length <= MAX_DEFINE_WORDS;
}

const element = (id: string) => document.getElementById(id) as HTMLElement;

export interface DictionaryOptions {
  lookup?: (query: string) => Promise<DictionaryLookup | null>;
  announce?: (message: string) => void;
  onFallbackFocus?: () => void;
}

export function setUpDictionary(options: DictionaryOptions = {}) {
  const lookup = options.lookup ?? defineWord;
  const announce = options.announce ?? (() => {});
  const onFallbackFocus = options.onFallbackFocus ?? (() => {});

  const panel = element("dictionary");
  const wordHeading = element("dictionary-word");
  const meta = element("dictionary-meta");
  const body = element("dictionary-body");
  const backButton = element("dictionary-back");
  const closeButton = element("dictionary-close");

  let requestId = 0;
  let history: string[] = [];
  let currentWord = "";
  let opener: HTMLElement | null = null;
  let anchorBox: SelectionBox | null = null;
  let justOpened = false;

  const restoreFocusInside = () => {
    if (!backButton.hidden) backButton.focus();
    else closeButton.focus();
  };

  const place = () => {
    const viewport = {
      width: window.innerWidth,
      height: window.innerHeight,
    };
    const size = {
      width: panel.offsetWidth || 360,
      height: panel.offsetHeight || 280,
    };
    const box = anchorBox ?? {
      left: viewport.width / 2 - 40,
      right: viewport.width / 2 + 40,
      top: 96,
      bottom: 120,
    };
    const { left, top } = placeNear(box, size, viewport, 12);
    panel.style.left = `${left}px`;
    panel.style.top = `${top}px`;
  };

  const renderEntry = (entry: DictionaryEntry) => {
    const section = document.createElement("div");
    section.className = "dictionary-entry";

    for (const group of entry.groups) {
      const groupEl = document.createElement("div");
      groupEl.className = "dictionary-group";

      const pos = document.createElement("h3");
      pos.className = "dictionary-pos";
      pos.textContent = POS_LABELS[group.partOfSpeech] ?? group.partOfSpeech;
      groupEl.append(pos);

      const list = document.createElement("ol");
      list.className = "dictionary-senses";

      const renderSense = (
        sense: DictionaryEntry["groups"][number]["senses"][number],
      ) => {
        const item = document.createElement("li");
        const def = document.createElement("p");
        def.className = "dictionary-def";
        def.textContent = sense.definition;
        item.append(def);

        if (sense.examples.length) {
          const ex = document.createElement("p");
          ex.className = "dictionary-example";
          ex.textContent = `"${sense.examples[0]}"`;
          item.append(ex);
        }

        if (sense.synonyms.length) {
          const synRow = document.createElement("div");
          synRow.className = "dictionary-synonyms";
          const label = document.createElement("span");
          label.className = "dictionary-syn-label";
          label.textContent = "Synonyms:";
          synRow.append(label);
          for (const synonym of sense.synonyms) {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "dictionary-synonym";
            btn.textContent = synonym;
            btn.addEventListener("click", () => {
              if (currentWord) history.push(currentWord);
              void showWord(synonym, true);
            });
            synRow.append(btn);
          }
          item.append(synRow);
        }
        return item;
      };

      const initial = group.senses.slice(0, INITIAL_SENSES_PER_POS);
      const rest = group.senses.slice(INITIAL_SENSES_PER_POS);
      for (const sense of initial) list.append(renderSense(sense));
      groupEl.append(list);

      if (rest.length) {
        const more = document.createElement("button");
        more.type = "button";
        more.className = "dictionary-more";
        more.textContent =
          rest.length === 1
            ? "Show 1 more sense"
            : `Show ${rest.length} more senses`;
        more.addEventListener("click", () => {
          const hadFocus = document.activeElement === more;
          for (const sense of rest) list.append(renderSense(sense));
          more.remove();
          if (hadFocus) restoreFocusInside();
          place();
        });
        groupEl.append(more);
      }

      section.append(groupEl);
    }

    return section;
  };

  const showWord = async (raw: string, keepFocusInside = false) => {
    const query = raw.trim();
    const id = ++requestId;
    const focusWasInside =
      keepFocusInside || panel.contains(document.activeElement);
    currentWord = query;
    const hidingFocusedBack =
      history.length === 0 && document.activeElement === backButton;
    backButton.hidden = history.length === 0;
    wordHeading.textContent = query;
    meta.textContent = "";
    meta.hidden = true;
    body.replaceChildren();
    body.scrollTop = 0;
    const loading = document.createElement("p");
    loading.className = "dictionary-status";
    loading.textContent = "Looking up…";
    body.append(loading);
    if (
      hidingFocusedBack ||
      (focusWasInside && !panel.contains(document.activeElement))
    ) {
      restoreFocusInside();
    }
    place();

    try {
      const result = await lookup(query);
      if (id !== requestId) return;
      body.replaceChildren();

      if (!result || !result.entries.length) {
        const empty = document.createElement("p");
        empty.className = "dictionary-status";
        empty.textContent = `No definition found for "${query}".`;
        body.append(empty);
        announce(`No definition found for ${query}.`);
        place();
        return;
      }

      const primary = result.entries[0];
      wordHeading.textContent = primary.displayLemma;
      if (primary.lemma !== result.matched) {
        meta.textContent = `From "${result.matched}"`;
        meta.hidden = false;
      }

      for (const [idx, entry] of result.entries.entries()) {
        if (idx > 0) {
          const divider = document.createElement("h3");
          divider.className = "dictionary-related";
          divider.textContent = `Related form: ${entry.displayLemma}`;
          body.append(divider);
        }
        body.append(renderEntry(entry));
      }

      if (focusWasInside && !panel.contains(document.activeElement)) {
        restoreFocusInside();
      }
      const firstDef = primary.groups[0]?.senses[0]?.definition ?? "";
      announce(
        firstDef
          ? `${primary.displayLemma}: ${firstDef}`
          : `Definition shown for ${primary.displayLemma}.`,
      );
      place();
    } catch (error) {
      if (id !== requestId) return;
      console.error(error);
      body.replaceChildren();
      const err = document.createElement("p");
      err.className = "dictionary-status";
      err.setAttribute("role", "alert");
      err.textContent = "Could not look up that word.";
      body.append(err);
      place();
    }
  };

  const close = () => {
    if (panel.hidden) return;
    requestId++;
    const hadFocus = panel.contains(document.activeElement);
    panel.hidden = true;
    history = [];
    currentWord = "";
    anchorBox = null;
    const back = opener;
    opener = null;
    if (hadFocus) {
      if (
        back &&
        back.isConnected &&
        !back.closest("[hidden]") &&
        back !== document.body &&
        back !== document.documentElement
      ) {
        back.focus();
      } else {
        onFallbackFocus();
      }
    }
  };

  const open = (
    query: string,
    near?: SelectionBox | null,
    from?: HTMLElement | null,
  ) => {
    history = [];
    anchorBox = near ?? null;
    opener = from ?? (document.activeElement as HTMLElement | null);
    justOpened = true;
    setTimeout(() => (justOpened = false));
    panel.hidden = false;
    focusInto(panel);
    void showWord(query);
  };

  /** Handles keys while the dictionary popover is open so layers behind it
   * never hijack Escape or scrolling. */
  const handleKey = (event: KeyboardEvent): boolean => {
    if (!panel.isConnected || panel.hidden) return false;
    if (event.isComposing || event.keyCode === 229) return false;
    if (event.metaKey || event.ctrlKey || event.altKey) return false;

    switch (event.key) {
      case "Escape":
        event.preventDefault();
        close();
        return true;
      case "ArrowDown":
        event.preventDefault();
        body.scrollTop += SCROLL_STEP_PX;
        return true;
      case "ArrowUp":
        event.preventDefault();
        body.scrollTop -= SCROLL_STEP_PX;
        return true;
      case "PageDown":
        event.preventDefault();
        body.scrollTop += Math.max(body.clientHeight * 0.8, SCROLL_STEP_PX);
        return true;
      case "PageUp":
        event.preventDefault();
        body.scrollTop -= Math.max(body.clientHeight * 0.8, SCROLL_STEP_PX);
        return true;
      case "ArrowLeft":
      case "ArrowRight":
        // Prevent background page turns or keyboard highlight movement while reading a definition.
        event.preventDefault();
        return true;
      default:
        return false;
    }
  };

  backButton.addEventListener("click", () => {
    const previous = history.pop();
    if (previous) void showWord(previous, true);
  });
  closeButton.addEventListener("click", close);

  window.addEventListener("resize", () => {
    if (panel.isConnected && !panel.hidden) place();
  });

  return {
    open,
    close,
    isOpen: () => !panel.hidden,
    handleKey,
    pageClicked: () => {
      if (!justOpened && !panel.hidden) close();
    },
    contains: (node: Node | null) => !!node && panel.contains(node),
  };
}
