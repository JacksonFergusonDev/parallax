// Highlights for the browser mock, from all three places. `?highlights=none`
// shows the empty view and `?highlights=many` a few thousand of them.
import type { Highlight } from "../api/bindings";
import { bookId } from "./ids";

function highlight(
  n: number,
  book_id: number,
  text: string | null,
  more: Partial<Highlight> = {},
): Highlight {
  const day = String((n % 27) + 1).padStart(2, "0");
  return {
    key: `mock:${n}`,
    book_id: bookId(book_id),
    text,
    note: null,
    chapter: null,
    color: null,
    sources: ["kobo"],
    created: `2026-10-${day}T20:00:00Z`,
    modified: null,
    on_device: true,
    position: n,
    place: {
      href: "c1.xhtml",
      cfi: "epubcfi(/6/4!/4/2,/1:0,/1:9)",
      quote: text,
      fraction: 0.2,
    },
    ...more,
  };
}

const SOME: Highlight[] = [
  highlight(1, 3, "I must not fear. Fear is the mind-killer.", {
    chapter: "Book One: Dune",
    note: "The litany. Compare with the film.",
    sources: ["kobo", "parallax"],
    color: "yellow",
  }),
  highlight(2, 3, "He who controls the spice controls the universe.", {
    chapter: "Book Two: Muad'Dib",
    on_device: false,
    place: null,
  }),
  highlight(3, 5, "It is a truth universally acknowledged.", {
    sources: ["parallax"],
    color: "blue",
    on_device: null,
  }),
  highlight(4, 5, null, {
    note: "Mr Bennet is the funny one.",
    chapter: "Page 14",
    sources: ["kindle"],
    place: null,
  }),
  highlight(
    5,
    7,
    "A very long passage, to see how one wraps: the sword had been quiet for so long that she had almost forgotten it was there, leaning against the wall beside the door, patient as ever and twice as dangerous as anything else in the room.",
    { sources: ["kindle"], chapter: "Page 201", place: null },
  ),
  highlight(6, 4, "The mind is its own place.", {
    sources: ["parallax"],
    color: "pink",
    on_device: null,
    note: "Satan, talking himself into it.",
  }),
];

export function mockHighlights(search: string): Highlight[] {
  const wanted = new URLSearchParams(search).get("highlights");
  if (wanted === "none") return [];
  if (wanted !== "many") return SOME;
  return Array.from({ length: 5000 }, (_, i) =>
    highlight(
      i + 10,
      (i % 8) + 1,
      `Passage ${i + 1}: something worth remembering about page ${i % 300}.`,
      {
        note: i % 7 === 0 ? "Come back to this." : null,
        chapter: `Chapter ${(i % 20) + 1}`,
      },
    ),
  );
}
