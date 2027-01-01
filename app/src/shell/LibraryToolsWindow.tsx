// What the Library tools window offers.
import { LibraryTools, type ToolGroup } from "../components/LibraryTools";
import type { LibraryActions } from "./useLibraryMenu";
import type { ShowDialog } from "./useDialogs";

const allBooks = (n: number) => `All ${n === 1 ? "1 book" : `${n} books`}`;

export function LibraryToolsWindow({
  actions,
  show,
  books,
  shown,
  selected,
  busy,
  onClose,
}: {
  actions: LibraryActions;
  show: ShowDialog;
  /** How many books are in the library, shown in it and selected. Some tools
   * act on those selected, or on all shown when there are none. */
  books: number;
  shown: number;
  selected: number;
  busy: boolean;
  onClose: () => void;
}) {
  const scope = selected
    ? `${selected} selected ${selected === 1 ? "book" : "books"}`
    : shown === books
      ? allBooks(shown)
      : `The ${shown === 1 ? "1 book" : `${shown} books`} shown`;
  const nothing = selected === 0 && shown === 0;
  const groups: ToolGroup[] = [
    {
      name: "Improve your books",
      tools: [
        {
          name: "Find metadata",
          about: "Fill in missing descriptions, series, genres and authors.",
          art: "metadata",
          scope,
          disabled: nothing,
          onPick: actions.enhance,
        },
        {
          name: "Find duplicates",
          about: "Compare copies of the same book and choose which to keep.",
          art: "duplicates",
          onPick: actions.findDuplicates,
        },
        {
          name: "Tidy genres",
          about: "Give each genre one name, so “sci-fi” and “SciFi” match.",
          art: "genres",
          onPick: () => show("tidyingGenres"),
        },
      ],
    },
    {
      name: "Protect your library",
      tools: [
        {
          name: "Check library",
          about: "Find and fix broken links, poor covers and missing authors.",
          art: "check",
          onPick: () => show("checking"),
        },
        {
          name: "Export library",
          about: "Save your books, edits and covers to share or back up.",
          art: "export",
          scope,
          disabled: busy || nothing,
          onPick: actions.exportBooks,
        },
        {
          name: "Revert changes",
          about: "Go back to how your library was before a change.",
          art: "revert",
          disabled: busy,
          onPick: () => show("reverting", "library"),
        },
      ],
    },
    {
      name: "Bring books and history in",
      tools: [
        {
          name: "Import from calibre",
          about: "Copy your books over. calibre's library stays as it is.",
          art: "calibre",
          onPick: () => show("calibre"),
        },
        {
          name: "Import from Goodreads",
          about: "Add your shelves, ratings and reading history.",
          art: "goodreads",
          onPick: () => show("goodreads"),
        },
        {
          name: "Add comic folder",
          about: "Turn a folder of page images into one comic.",
          art: "comic",
          disabled: busy,
          onPick: actions.addComicFolder,
        },
      ],
    },
  ];
  return (
    <LibraryTools
      featured={{
        name: "Tune up library",
        about:
          "Do it all in one go: repair books, fill in details, tidy genres and improve covers. It asks before anything it isn't sure of.",
        art: "tune-up",
        scope: allBooks(books),
        disabled: busy,
        onPick: () => show("tuningUp"),
      }}
      groups={groups}
      onClose={onClose}
    />
  );
}
